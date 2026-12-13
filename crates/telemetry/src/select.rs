use crate::BackendKind;

/// Backend currently in use (distinct from the configured mode).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ActiveBackend {
    HyperDx,
    Rustrak,
    Noop,
}

/// Pick the backend to use next from the configured mode and probe results.
/// `current` is accepted for call-site symmetry and future hysteresis; the
/// current rules ignore it (explicit modes always win, auto prefers HyperDX).
pub fn next_backend(
    mode: BackendKind,
    _current: ActiveBackend,
    hyperdx_alive: bool,
    rustrak_alive: bool,
) -> ActiveBackend {
    match mode {
        BackendKind::Off => ActiveBackend::Noop,
        BackendKind::HyperDx => ActiveBackend::HyperDx,
        BackendKind::Rustrak => ActiveBackend::Rustrak,
        BackendKind::Auto => {
            if hyperdx_alive {
                ActiveBackend::HyperDx
            } else if rustrak_alive {
                ActiveBackend::Rustrak
            } else {
                ActiveBackend::Noop
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{next_backend, ActiveBackend, BackendKind};

    #[test]
    fn auto_both_alive_prefers_hyperdx() {
        assert_eq!(
            next_backend(BackendKind::Auto, ActiveBackend::Noop, true, true),
            ActiveBackend::HyperDx
        );
    }

    #[test]
    fn auto_only_rustrak_alive_uses_rustrak() {
        assert_eq!(
            next_backend(BackendKind::Auto, ActiveBackend::Noop, false, true),
            ActiveBackend::Rustrak
        );
    }

    #[test]
    fn auto_both_dead_is_noop() {
        assert_eq!(
            next_backend(BackendKind::Auto, ActiveBackend::Rustrak, false, false),
            ActiveBackend::Noop
        );
    }

    #[test]
    fn auto_hyperdx_returned_switches_from_rustrak() {
        assert_eq!(
            next_backend(BackendKind::Auto, ActiveBackend::Rustrak, true, true),
            ActiveBackend::HyperDx
        );
    }

    #[test]
    fn auto_ignores_current_when_hyperdx_dies() {
        assert_eq!(
            next_backend(BackendKind::Auto, ActiveBackend::HyperDx, false, true),
            ActiveBackend::Rustrak
        );
    }

    #[test]
    fn explicit_hyperdx_mode_ignores_probes() {
        assert_eq!(
            next_backend(BackendKind::HyperDx, ActiveBackend::Noop, false, false),
            ActiveBackend::HyperDx
        );
        assert_eq!(
            next_backend(BackendKind::HyperDx, ActiveBackend::Rustrak, true, true),
            ActiveBackend::HyperDx
        );
    }

    #[test]
    fn explicit_rustrak_mode_ignores_probes() {
        assert_eq!(
            next_backend(BackendKind::Rustrak, ActiveBackend::HyperDx, true, false),
            ActiveBackend::Rustrak
        );
        assert_eq!(
            next_backend(BackendKind::Rustrak, ActiveBackend::Noop, false, true),
            ActiveBackend::Rustrak
        );
    }

    #[test]
    fn off_mode_is_noop() {
        assert_eq!(
            next_backend(BackendKind::Off, ActiveBackend::HyperDx, true, true),
            ActiveBackend::Noop
        );
    }
}
