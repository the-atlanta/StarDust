import StardustClient

// MARK: - Launch state machine

extension AppState {
    /// Starts the game when the build is installed and not running.
    ///
    /// - Returns: The operation task, or `nil` when no operation started.
    ///   Tests await the returned task to observe the final state.
    @discardableResult
    func play() -> Task<Void, Never>? {
        guard let build = launchBuild, build.installed, !build.running else { return nil }
        guard !isBanned else {
            toast(String(localized: "Server access is restricted"), icon: "hand.raised.fill")
            return nil
        }
        // Incompatible mods warn, never refuse: surface the first warning
        // and launch anyway (the Build screen banner carries the rest).
        if let warning = launchWarnings.first {
            toast(warning, icon: "exclamationmark.triangle.fill")
        }
        return perform(.launching) { try await $0.launch(progress: self.progressHandler) }
    }

    /// Installs the build files when they are missing.
    ///
    /// - Returns: The operation task, or `nil` when no operation started.
    @discardableResult
    func install() -> Task<Void, Never>? {
        guard launchBuild?.installed == false else { return nil }
        return perform(.downloading) { try await $0.install(progress: self.progressHandler) }
    }

    /// Cancels a running operation, or stops the running game.
    func stop() {
        if launchState.isBusy {
            launchTask?.cancel()
        } else if launchState.isRunning {
            perform(.preparing) { try await $0.stop() }
        }
    }

    /// Closes the progress sheet after success or cancel; a failure keeps
    /// it open. Done through state: the sheet's own `dismiss()` can no-op
    /// while the game window has taken the focus.
    private func closeFinishedProgressSheet() {
        if case .failed = launchState { return }
        if activeSheet == .progress { activeSheet = nil }
    }

    /// Returns the UI to idle when the game exits and reports a crash.
    private func watchGameExit() {
        Task { [weak self, backend] in
            guard let crash = try? await backend.awaitGameExit() else {
                self?.gameDidExit(backend: backend)
                return
            }
            let title = String(localized: "Minecraft crashed. The report is in Logs.")
            ClientLogStore.shared.append(
                source: .launcher, level: .error, target: "launch", message: "game crashed: \(crash)")
            self?.toast(crash.isEmpty ? title : "\(title)\n\(crash)", icon: "exclamationmark.octagon.fill")
            self?.gameDidExit(backend: backend)
        }
    }

    private func gameDidExit(backend: any LauncherBackend) {
        Task {
            guard launchTask == nil, launchState == .running,
                let build = try? await backend.build(), !build.running
            else { return }
            launchBuild = build
            launchState = .idle
        }
    }

    /// Bridges backend progress events onto the main actor.
    private var progressHandler: @Sendable (OperationProgress) -> Void {
        { [weak self] progress in
            Task { @MainActor [weak self] in
                self?.launchProgress = progress
            }
        }
    }

    /// Waits until the current operation finishes, if one is running.
    func waitForLaunchOperation() async {
        await launchTask?.value
    }

    /// Runs `operation` and keeps ``LaunchState`` and ``launchBuild`` in sync.
    ///
    /// Only one operation runs at a time. Cancellation returns to the state
    /// implied by the last build snapshot instead of showing an error.
    @discardableResult
    private func perform(
        _ state: LaunchState,
        operation: @escaping @Sendable (any LauncherBackend) async throws -> LauncherBuild
    ) -> Task<Void, Never>? {
        guard launchTask == nil else { return nil }
        launchState = state
        launchProgress = nil
        ClientLogStore.shared.append(
            source: .launcher, level: .info, target: "launch",
            message: "operation started: \(state)")
        let task = Task { [weak self, backend] in
            guard let self else { return }
            defer {
                self.launchTask = nil
                self.launchProgress = nil
                self.closeFinishedProgressSheet()
            }
            do {
                let result = try await operation(backend)
                self.launchBuild = result
                self.launchState = result.running ? .running : .idle
                ClientLogStore.shared.append(
                    source: .launcher, level: .info, target: "launch",
                    message: "operation finished: \(state) running=\(result.running)")
                self.notifyFinished(state)
                if result.running { self.watchGameExit() }
            } catch is CancellationError {
                self.launchState = self.launchBuild?.running == true ? .running : .idle
                self.toast(String(localized: "Operation cancelled"), icon: "xmark.circle")
            } catch {
                let text = Self.humanErrorText(error)
                ClientLogStore.shared.append(
                    source: .launcher, level: .warn, target: "launch",
                    message: "\(state) failed: \(text)")
                self.launchState = .failed(text)
                self.toast(text, icon: "exclamationmark.triangle.fill")
            }
        }
        launchTask = task
        return task
    }
}
