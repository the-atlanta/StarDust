import CPCRE2
import Dispatch
import Foundation

/// A compiled PCRE2 pattern with a bounded match context.
///
/// The type wraps `libpcre2-8` directly: patterns are compiled once in UTF-8
/// mode with Unicode character properties, and every match runs with match,
/// depth and heap limits plus a wall-clock budget. The callout installed on
/// the match context aborts a match that exceeds the budget or whose task was
/// cancelled, so a pathological pattern cannot freeze the interface.
final class PCRE2Pattern {
    private let code: OpaquePointer
    private let context: OpaquePointer
    private let data: OpaquePointer
    private let budget = SearchBudget()

    /// Compiles `pattern`.
    ///
    /// - Parameter pattern: A PCRE2 expression, at most 8 KiB of UTF-8.
    /// - Throws: ``LogSearchError`` when the pattern is invalid or a PCRE2
    ///   resource cannot be allocated.
    init(_ pattern: String) throws {
        guard pattern.utf8.count <= 8_192 else { throw LogSearchError.resourceLimit }
        var error: Int32 = 0
        var offset = 0
        let code = pattern.utf8CString.withUnsafeBufferPointer { bytes in
            bytes.baseAddress!.withMemoryRebound(to: UInt8.self, capacity: bytes.count) {
                pcre2_compile_8($0, bytes.count - 1, PCRE2_UTF | PCRE2_UCP | PCRE2_NEVER_BACKSLASH_C | PCRE2_AUTO_CALLOUT, &error, &offset, nil)
            }
        }
        guard let code else {
            var message = [UInt8](repeating: 0, count: 256)
            let size = pcre2_get_error_message_8(error, &message, message.count)
            throw LogSearchError.invalidPattern(offset: offset, message: size > 0
                ? String(decoding: message.prefix(Int(size)), as: UTF8.self) : "Error \(error)")
        }
        guard let context = pcre2_match_context_create_8(nil) else {
            pcre2_code_free_8(code)
            throw LogSearchError.resourceLimit
        }
        guard let data = pcre2_match_data_create_from_pattern_8(code, nil) else {
            pcre2_match_context_free_8(context)
            pcre2_code_free_8(code)
            throw LogSearchError.resourceLimit
        }
        self.code = code
        self.context = context
        self.data = data
        pcre2_set_match_limit_8(context, 25_000)
        pcre2_set_depth_limit_8(context, 256)
        pcre2_set_heap_limit_8(context, 512)
        pcre2_set_callout_8(context, { _, data in
            guard let data else { return 0 }
            let budget = Unmanaged<SearchBudget>.fromOpaque(UnsafeRawPointer(data)).takeUnretainedValue()
            return Task.isCancelled || budget.expired ? PCRE2_ERROR_CALLOUT : 0
        }, Unmanaged.passUnretained(budget).toOpaque())
    }

    deinit {
        pcre2_match_data_free_8(data)
        pcre2_match_context_free_8(context)
        pcre2_code_free_8(code)
    }

    /// Returns whether `text` contains a match.
    ///
    /// - Parameter text: The UTF-8 text to search.
    /// - Throws: ``LogSearchError`` when the match exceeds a limit,
    ///   `CancellationError` when the task is cancelled.
    func matches(_ text: String) throws -> Bool {
        try Task.checkCancellation()
        guard !budget.expired else { throw LogSearchError.resourceLimit }
        let result = text.utf8CString.withUnsafeBufferPointer { bytes in
            bytes.baseAddress!.withMemoryRebound(to: UInt8.self, capacity: bytes.count) {
                pcre2_match_8(code, $0, bytes.count - 1, 0, 0, data, context)
            }
        }
        if result >= 0 { return true }
        switch result {
        case PCRE2_ERROR_NOMATCH: return false
        case PCRE2_ERROR_CALLOUT:
            try Task.checkCancellation()
            throw LogSearchError.resourceLimit
        case PCRE2_ERROR_MATCHLIMIT, PCRE2_ERROR_DEPTHLIMIT, PCRE2_ERROR_HEAPLIMIT:
            throw LogSearchError.resourceLimit
        default: throw LogSearchError.matchingFailed
        }
    }
}

/// A wall-clock budget shared by every match of one compiled pattern.
private final class SearchBudget {
    private let deadline = DispatchTime.now() + .seconds(3)

    /// Whether the budget has been exhausted.
    var expired: Bool { DispatchTime.now() >= deadline }
}
