//! User executables made from the original MiniOS application sources.
pub fn lookup(name: &str) -> Option<&'static [u8]> {
    match name {
        "shell" => Some(include_bytes!(concat!(
            env!("MINIOS_SHELL_APP_DIR"),
            "/shell"
        ))),
        "hello" => Some(include_bytes!(concat!(
            env!("MINIOS_SHELL_APP_DIR"),
            "/hello"
        ))),
        "sum" => Some(include_bytes!(concat!(
            env!("MINIOS_SHELL_APP_DIR"),
            "/sum"
        ))),
        "upper" => Some(include_bytes!(concat!(
            env!("MINIOS_SHELL_APP_DIR"),
            "/upper"
        ))),
        "wc" => Some(include_bytes!(concat!(env!("MINIOS_SHELL_APP_DIR"), "/wc"))),
        "cat" => Some(include_bytes!(concat!(
            env!("MINIOS_SHELL_APP_DIR"),
            "/cat"
        ))),
        "cowdemo" => Some(include_bytes!(concat!(
            env!("MINIOS_SHELL_APP_DIR"),
            "/cowdemo"
        ))),
        "heapdemo" => Some(include_bytes!(concat!(
            env!("MINIOS_SHELL_APP_DIR"),
            "/heapdemo"
        ))),
        "vmstat" => Some(include_bytes!(concat!(
            env!("MINIOS_SHELL_APP_DIR"),
            "/vmstat"
        ))),
        _ => None,
    }
}
