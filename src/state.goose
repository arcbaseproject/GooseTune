struct App {
    distro: u8[256] = [0; 256], distro_len: i64 = 0, desktop: u8[256] = [0; 256], desktop_len: i64 = 0,
    kernel_key: i32 = 0, kernel_value: mygoose::TextInput = mygoose::TextInput {}, persistent: bool = false, kernel_preview: bool = false,
    game_active: bool = false, game_start: i64 = 0, game_end: i64 = 0, game_cpu: f64 = 0.0, game_samples: i32 = 0, previous_cpu: f64 = -1.0,
    benchmarking: bool = false, bench_text: u8[384] = [0; 384], bench_len: i64 = 0, bench_kind: i32 = 0,
    operation: i32 = 0, job_state: i32 = 0, job_page: i32 = -1, report_page: i32 = 0, confirm_job: bool = false,
    argument: mygoose::TextInput = mygoose::TextInput {}, second: mygoose::TextInput = mygoose::TextInput {}, third: mygoose::TextInput = mygoose::TextInput {},
    scanned: i32 = -1, offset: i32 = 0, filter: mygoose::TextInput = mygoose::TextInput {},
    monitor: mygoose::Monitor = mygoose::Monitor {},
    navigation: mygoose::ScrollAreaState = mygoose::ScrollAreaState {},
    overview_scroll: mygoose::ScrollAreaState = mygoose::ScrollAreaState {}, readings: f64[6] = [-1.0; 6],
    toast_until: i64 = 0,
    logging: bool = false, log_error: bool = false,
    system_theme: bool = false, system_light: bool = false, fahrenheit: bool = false, blue: bool = false, quiet: bool = false, settings_query: mygoose::TextInput = mygoose::TextInput {},
    nixos: bool = false,
    light: bool = false, prefs_error: bool = false,
    collapsed: bool = false,
    slow: bool = false,
    confirm: i32 = -1, result: i32 = 0,
    sampled: bool = false, sample_error: bool = false,
    last: i64 = 0
}
let pages: const u8[:][23] = ["Overview", "Processes", "Processor", "Memory", "Graphics", "Storage", "Network", "System", "Diagnostics", "Governor", "Settings", "Kernel", "Block devices", "Interfaces", "Sensors", "Benchmarks", "Services", "Gaming", "Kernel tuning", "Profiles", "History", "System tools", "Device tuning"];
