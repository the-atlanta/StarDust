//! Minecraft runtime: каталог Mojang (version/libraries/assets/natives),
//! guard процесса и классификация выхода, автомат запуска (Task 4).

pub mod catalog;
pub mod crash_detect;
pub mod launch;
pub mod probe_linux;
#[cfg(target_os = "macos")]
pub mod probe_macos;
#[cfg(target_os = "windows")]
pub mod probe_windows;
pub mod process_guard;
