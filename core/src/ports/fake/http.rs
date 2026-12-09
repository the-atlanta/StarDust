use super::*;

// ---------- FakeHttpClient ----------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordedRequest {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
struct FakeRoute {
    method: String,
    url_prefix: String,
    status: u16,
    headers: Vec<(String, String)>,
    chunks: Vec<Vec<u8>>,
    fail_after_chunks: Option<usize>,
}

#[derive(Debug)]
struct FakeRouteEntry {
    method: String,
    url_prefix: String,
    queue: std::collections::VecDeque<FakeRoute>,
    last: Option<FakeRoute>,
    repeat_single: bool,
}

#[derive(Debug, Clone, Default)]
pub struct FakeHttpClient {
    state: Arc<Mutex<FakeHttpState>>,
}

#[derive(Debug, Default)]
struct FakeHttpState {
    routes: Vec<FakeRouteEntry>,
    requests: Vec<RecordedRequest>,
    chunks_read: Arc<Mutex<usize>>,
}

impl FakeHttpClient {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add_route(
        &self,
        method: &str,
        url_prefix: &str,
        status: u16,
        headers: Vec<(String, String)>,
        chunks: Vec<Vec<u8>>,
    ) {
        self.add_route_impl(method, url_prefix, status, headers, chunks, None);
    }

    pub fn add_route_failing(
        &self,
        method: &str,
        url_prefix: &str,
        status: u16,
        headers: Vec<(String, String)>,
        chunks: Vec<Vec<u8>>,
        fail_after_chunks: usize,
    ) {
        self.add_route_impl(
            method,
            url_prefix,
            status,
            headers,
            chunks,
            Some(fail_after_chunks),
        );
    }

    /// Последовательность ответов на один маршрут: каждый запрос потребляет
    /// следующий ответ; после исчерпания повторяется последний.
    pub fn add_route_sequence(
        &self,
        method: &str,
        url_prefix: &str,
        responses: Vec<(u16, Vec<(String, String)>, Vec<Vec<u8>>)>,
    ) {
        self.add_route_sequence_failing(
            method,
            url_prefix,
            responses
                .into_iter()
                .map(|(status, headers, chunks)| (status, headers, chunks, None))
                .collect(),
        );
    }

    /// Как `add_route_sequence`, но с опциональным обрывом стрима на чанке.
    pub fn add_route_sequence_failing(
        &self,
        method: &str,
        url_prefix: &str,
        responses: Vec<(u16, Vec<(String, String)>, Vec<Vec<u8>>, Option<usize>)>,
    ) {
        let mut queue = std::collections::VecDeque::new();
        for (status, headers, chunks, fail_after_chunks) in responses {
            queue.push_back(FakeRoute {
                method: method.to_string(),
                url_prefix: url_prefix.to_string(),
                status,
                headers,
                chunks,
                fail_after_chunks,
            });
        }
        self.state
            .lock()
            .expect("FakeHttpClient mutex отравлен")
            .routes
            .push(FakeRouteEntry {
                method: method.to_string(),
                url_prefix: url_prefix.to_string(),
                queue,
                last: None,
                repeat_single: false,
            });
    }

    pub fn chunks_read(&self) -> usize {
        *self
            .state
            .lock()
            .expect("FakeHttpClient mutex отравлен")
            .chunks_read
            .lock()
            .expect("FakeHttpClient chunks mutex отравлен")
    }

    fn add_route_impl(
        &self,
        method: &str,
        url_prefix: &str,
        status: u16,
        headers: Vec<(String, String)>,
        chunks: Vec<Vec<u8>>,
        fail_after_chunks: Option<usize>,
    ) {
        let mut queue = std::collections::VecDeque::new();
        queue.push_back(FakeRoute {
            method: method.to_string(),
            url_prefix: url_prefix.to_string(),
            status,
            headers,
            chunks,
            fail_after_chunks,
        });
        self.state
            .lock()
            .expect("FakeHttpClient mutex отравлен")
            .routes
            .push(FakeRouteEntry {
                method: method.to_string(),
                url_prefix: url_prefix.to_string(),
                queue,
                last: None,
                repeat_single: true,
            });
    }

    pub fn requests(&self) -> Vec<RecordedRequest> {
        self.state
            .lock()
            .expect("FakeHttpClient mutex отравлен")
            .requests
            .clone()
    }
}

#[async_trait]
impl HttpClient for FakeHttpClient {
    async fn execute_once(&self, req: HttpRequest) -> Result<HttpResponse> {
        let req_body: Vec<u8> = match req.body {
            Some(mut stream) => {
                let mut all = Vec::new();
                while let Some(chunk) = stream.next().await {
                    match chunk {
                        Ok(bytes) => all.extend_from_slice(&bytes),
                        Err(_) => break,
                    }
                }
                all
            }
            None => Vec::new(),
        };
        let (route, chunks_counter) = {
            let mut st = self.state.lock().expect("FakeHttpClient mutex отравлен");
            st.requests.push(RecordedRequest {
                method: req.method.clone(),
                url: req.url.clone(),
                headers: req.headers.clone(),
                body: req_body,
            });
            let entry = st.routes.iter_mut().find(|r| {
                r.method.eq_ignore_ascii_case(&req.method) && req.url.starts_with(&r.url_prefix)
            });
            let found = entry.and_then(|entry| {
                if entry.repeat_single {
                    entry.queue.front().cloned()
                } else if let Some(next) = entry.queue.pop_front() {
                    entry.last = Some(next.clone());
                    Some(next)
                } else {
                    entry.last.clone()
                }
            });
            (found, st.chunks_read.clone())
        };
        let route = match route {
            Some(r) => r,
            None => {
                return Err(DomainError::new(
                    ErrorKind::NetworkTransient,
                    "http.no_route",
                    true,
                ))
            }
        };
        let mut items: Vec<Result<Bytes>> = Vec::new();
        for (i, chunk) in route.chunks.iter().enumerate() {
            if route.fail_after_chunks == Some(i) {
                items.push(Err(DomainError::new(
                    ErrorKind::NetworkTransient,
                    "http.stream_aborted",
                    true,
                )));
                break;
            }
            items.push(Ok(Bytes::copy_from_slice(chunk)));
        }
        let counting = futures_util::stream::unfold(
            (items.into_iter(), chunks_counter),
            |(mut iter, counter)| async move {
                iter.next().map(|item| {
                    *counter.lock().expect("FakeHttpClient chunks mutex отравлен") += 1;
                    (item, (iter, counter))
                })
            },
        );
        let body: ByteStream = Box::pin(counting);
        Ok(HttpResponse {
            status: route.status,
            headers: route.headers,
            body,
        })
    }
}
