import Observation
import StardustClient

/// The logic behind the log viewer: loading a snapshot and filtering it.
///
/// Filtering runs off the main actor and checks cancellation between chunks,
/// so typing in the search field never blocks the window.
@MainActor
@Observable
final class LogsModel {
    /// The rendered result of one filtered snapshot.
    struct Output: Equatable, Sendable {
        /// The joined lines.
        var text = ""
        /// How many lines the text contains.
        var count = 0
        /// The filtered entries themselves (for attributed rendering).
        var entries: [LauncherLogEntry] = []
    }

    /// Identifies a filter run.
    ///
    /// The run repeats whenever the query changes, a snapshot finishes
    /// loading, or the user asks for a reload.
    struct Request: Equatable {
        let query: LogQuery
        let loaded: Bool
        let revision: Int
        let generation: Int
    }

    /// The filter, search and sort the user configured.
    var query = LogQuery()
    /// The last loaded snapshot.
    var entries: [LauncherLogEntry] = []
    /// The last completed filter output.
    var output = Output()
    /// Whether a snapshot is being loaded.
    var isLoading = true
    /// Why the snapshot could not be loaded, if it failed.
    var loadError: String?
    /// Why the search failed, if it did.
    var searchError: String?
    /// The query that produced ``output``.
    var completedQuery: LogQuery?
    /// Bumped to reload the snapshot.
    var reloadToken = 0
    /// Bumped after every snapshot/local refresh so the filter pass
    /// reruns even when query and reload token are unchanged.
    private(set) var loadGeneration = 0

    /// Whether ``output`` belongs to the current query.
    var hasCurrentOutput: Bool { completedQuery == query }

    /// Whether the search pattern is interpreted as a PCRE2 expression.
    ///
    /// The log view exposes this as the "Regex Support" checkbox: off is a
    /// literal, case-insensitive substring search; on passes the same text
    /// to `LogQuery` as a PCRE2 pattern.
    var regexEnabled: Bool {
        get { query.mode == .pcre2 }
        set { query.mode = newValue ? .pcre2 : .text }
    }

    /// The current filter request.
    var request: Request {
        Request(query: query, loaded: !isLoading, revision: reloadToken, generation: loadGeneration)
    }

    /// Re-reads the snapshot without the loading state, for Follow.
    func refresh(from backend: any LauncherBackend) async {
        guard !isLoading, var fresh = try? await backend.logs() else { return }
        fresh += ClientLogStore.shared.entries()
        fresh.sort { $0.timestamp < $1.timestamp }
        guard fresh.last != entries.last else { return }
        entries = fresh
        loadGeneration += 1
    }

    /// Loads a log snapshot.
    ///
    /// - Parameter backend: The backend that serves the logs.
    func load(from backend: any LauncherBackend) async {
        isLoading = true
        completedQuery = nil
        do {
            // Core/game lines plus the client's own Launcher/Protocol
            // ring buffer, merged by time in the filter pass.
            entries = try await backend.logs() + ClientLogStore.shared.entries()
            entries.sort { $0.timestamp < $1.timestamp }
            loadError = nil
        } catch is CancellationError {
            return
        } catch {
            // Core unreachable: local entries still render (the view
            // shows the human error as a banner above them).
            entries = ClientLogStore.shared.entries()
            loadError = AppState.humanErrorText(error)
        }
        isLoading = false
        loadGeneration += 1
    }

    /// Re-reads the local Launcher/Protocol ring buffer into the
    /// snapshot (core-down live tail: new local lines appear without
    /// reopening the screen). Core/game lines are kept as loaded.
    func refreshLocalEntries() {
        let local = ClientLogStore.shared.entries()
        let core = entries.filter { $0.source == .game || $0.source == .core }
        entries = (core + local).sorted { $0.timestamp < $1.timestamp }
        loadGeneration += 1
    }

    /// Filters the snapshot for the current query.
    ///
    /// Pattern edits are debounced by 150 ms. A stale or cancelled run leaves
    /// the previous output in place.
    func updateOutput() async {
        guard !isLoading else { return }
        let query = self.query
        let entries = self.entries
        do {
            if !query.pattern.isEmpty { try await Task.sleep(for: .milliseconds(150)) }
            let worker = Task.detached(priority: .userInitiated) {
                let filtered = try query.apply(to: entries)
                return Output(
                    text: filtered.map(\.rendered).joined(separator: "\n"),
                    count: filtered.count,
                    entries: filtered
                )
            }
            let next = try await withTaskCancellationHandler {
                try await worker.value
            } onCancel: {
                worker.cancel()
            }
            try Task.checkCancellation()
            output = next
            searchError = nil
            completedQuery = query
        } catch is CancellationError {
            return
        } catch {
            guard !Task.isCancelled else { return }
            output = Output()
            searchError = error.localizedDescription
            completedQuery = query
        }
    }
}
