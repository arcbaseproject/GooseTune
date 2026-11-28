fn commands_page(s: App&, c: mygoose::Context&) {
    let labels: const u8[:][22] = ["List profiles", "Preview profile", "Create profile", "Edit profile", "Duplicate profile", "Import profile", "Export profile", "Apply profile", "View history", "Export backup", "Startup analysis", "TRIM information", "Connections", "Filesystems", "SMART health", "NVIDIA telemetry", "Ping host", "GameMode status", "Dependency detection", "Inspect device setting", "Apply device setting", "Restore device setting"];
    let first: i32 = match s.monitor.page { 19 => 0, 20 => 8, 21 => 10, _ => 19 };
    let end: i32 = match s.monitor.page { 19 => 8, 20 => 10, 21 => 19, _ => 22 };
    if s.operation < first || s.operation >= end { s.operation = first; s.confirm_job = false; }
    if !s.confirm_job && s.job_state != 1 {
        var index: i64 = s.operation - first;
        if mygoose::select(c, labels[first..end], index, mygoose::SelectOptions { width: 260.0, key: "command-action" }) {
            s.operation = first + index as! i32; s.job_page = -1;
        }
    }
    let op = s.operation;
    if s.confirm_job { mygoose::text(c, labels[op], mygoose::TextOptions { bold: true }); }
    let single = op == 1 || (op >= 2 && op <= 7) || op == 9 || op == 14 || op == 16 || op == 19 || op == 20;
    let double = op == 2 || op == 3 || op == 4 || op == 6 || op == 19 || op == 20;
    if single {
        let prompt = match op { 5, 9 => "File path", 14 => "Block device name", 16 => "Host", 19, 20 => "Setting: epp, scheduler, thp or congestion", _ => "Profile name" };
        mygoose::text(c, prompt);
        if s.confirm_job { mygoose::text(c, s.argument.bytes); } else { mygoose::text_input(c, s.argument, mygoose::InputOptions { width: 300.0, key: "command-first" }); }
    }
    if double {
        mygoose::text(c, match op { 4 => "New profile name", 6 => "New export file", 19, 20 => "CPU policy, disk name or system", _ => "Governor" });
        if s.confirm_job { mygoose::text(c, s.second.bytes); } else { mygoose::text_input(c, s.second, mygoose::InputOptions { width: 300.0, key: "command-second" }); }
    }
    if op == 20 {
        mygoose::text(c, "Target value");
        if s.confirm_job { mygoose::text(c, s.third.bytes); } else { mygoose::text_input(c, s.third, mygoose::InputOptions { width: 300.0, key: "command-third" }); }
    }
    if s.job_state != 1 {
        if mygoose::button(c, if s.confirm_job { "Confirm" } else { labels[op] }, mygoose::ButtonOptions { primary: true, key: "run-command" }) {
            if !s.confirm_job && (op == 3 || op == 7 || op == 20 || op == 21) {
                s.confirm_job = true;
                if op == 7 || op == 20 {
                    s.job_state = tune::gt_command(if op == 7 { 1 } else { 19 }, s.argument.bytes, s.second.bytes, s.third.bytes);
                    s.job_page = s.monitor.page; s.report_page = 0;
                }
            } else {
                s.confirm_job = false; s.job_page = s.monitor.page; s.report_page = 0;
                s.job_state = tune::gt_command(op, s.argument.bytes, s.second.bytes, s.third.bytes);
            }
        }
        if s.confirm_job && mygoose::button(c, "Cancel") { s.confirm_job = false; }
    }
    if s.job_page == s.monitor.page && s.job_state != 0 {
        mygoose::text(c, match s.job_state { 1 => "Working…", 2 => "Completed", -1 => "Cannot start operation. Check fields and installation.", _ => "Operation failed" });
        if s.job_state != 1 {
            var line: u8[512] = [0; 512];
            for i: i32 in 10 { let n = tune::gt_report(s.report_page + i, line); if n > 0 { mygoose::text(c, line[..n]); } }
            if s.report_page > 0 && mygoose::button(c, "Previous results") { s.report_page -= 10; }
            if tune::gt_report(s.report_page + 10, line) > 0 && mygoose::button(c, "More results") { s.report_page += 10; }
        }
    }
}
