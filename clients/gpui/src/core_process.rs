//! Ядро едет в комплекте: если оно не запущено, клиент поднимает exe рядом
//! с собой (как `CoreProcess.cs` в WinUI). Ядро переживает закрытие клиента.

#[cfg(windows)]
pub(crate) fn ensure() {
    use std::net::{SocketAddr, TcpStream};
    use std::os::windows::process::CommandExt as _;
    use std::time::Duration;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let address = std::env::var("STARDUST_GRPC_ADDR").unwrap_or_else(|_| "127.0.0.1:47627".into());
    let listening = address
        .parse::<SocketAddr>()
        .is_ok_and(|a| TcpStream::connect_timeout(&a, Duration::from_millis(200)).is_ok());
    let Ok(me) = std::env::current_exe() else { return };
    let core = me.with_file_name("stardust-core.exe");
    if listening || !core.is_file() {
        return;
    }
    let mut command = std::process::Command::new(core);
    command.creation_flags(CREATE_NO_WINDOW);
    // Чтобы ядро знало, где этот клиент, и могло вернуться к нему.
    if std::env::var_os("STARDUST_LAUNCHER_PATH_GPUI").is_none() {
        command.env("STARDUST_LAUNCHER_PATH_GPUI", &me);
    }
    if std::env::var_os("STARDUST_SERVER_URL").is_none() {
        command.env("STARDUST_SERVER_URL", "https://admin.zeragorn.xyz");
    }
    // Не вышло — экран сам покажет, что ядра нет.
    let _ = command.spawn();
}

#[cfg(not(windows))]
pub(crate) fn ensure() {}
