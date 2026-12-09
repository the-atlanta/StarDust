use super::*;

// ---------- FakeDnsResolver (Task 2) ----------

#[derive(Debug, Default)]
pub struct FakeDnsResolver {
    map: Mutex<HashMap<String, Vec<IpAddr>>>,
    queries: Mutex<Vec<String>>,
}

impl FakeDnsResolver {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add(&self, host: &str, ips: Vec<IpAddr>) {
        self.map
            .lock()
            .expect("FakeDnsResolver mutex отравлен")
            .insert(host.to_string(), ips);
    }

    pub fn add_ip(&self, host: &str, ip: IpAddr) {
        self.add(host, vec![ip]);
    }

    pub fn queries(&self) -> Vec<String> {
        self.queries.lock().expect("FakeDnsResolver mutex отравлен").clone()
    }
}

#[async_trait]
impl crate::backend::DnsResolver for FakeDnsResolver {
    async fn resolve(&self, host: &str) -> Result<Vec<IpAddr>> {
        self.queries
            .lock()
            .expect("FakeDnsResolver mutex отравлен")
            .push(host.to_string());
        if let Ok(ip) = host.parse::<IpAddr>() {
            return Ok(vec![ip]);
        }
        match self
            .map
            .lock()
            .expect("FakeDnsResolver mutex отравлен")
            .get(host)
        {
            Some(ips) => Ok(ips.clone()),
            None => Err(DomainError::new(ErrorKind::NetworkTransient, "net.dns_failed", true)),
        }
    }
}

// ---------- FakeProcessRunner ----------
