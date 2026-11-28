fn desktop(s: App&) {
    if !mygoose::mg_open("GooseTune", 1140, 800, false) {
        print("Cannot open the X11 display. On Wayland, enable XWayland.");
        return;
    }
    var c = mygoose::Context {}; var cache = mygoose::SceneCache {};
    mygoose::build_frame(c, s, mygoose::mg_width(), mygoose::mg_height(), view);
    if mygoose::damage(c, cache) { mygoose::monitor_paint(c); }
    if mygoose::mg_dump_requested() {
        let deadline = mygoose::mg_clock_ns() + 2000000000;
        while !s.sampled && !s.sample_error && mygoose::mg_clock_ns() < deadline {
            sleep_ms(10);
            mygoose::build_frame(c, s, mygoose::mg_width(), mygoose::mg_height(), view);
        }
        if mygoose::damage(c, cache) { mygoose::monitor_paint(c); }
        assert(mygoose::mg_dump());
    }
    else {
        while true {
            let interval: i64 = if s.slow { 3000 } else { 1000 };
            var wait = clamp(interval - (mygoose::mg_clock_ns() - s.last) / 1000000, 1, interval) as! i32;
            if (!s.sampled && !s.sample_error) || s.benchmarking || s.job_state == 1 || s.result == 1 { wait = min(wait, 100); }
            let event = mygoose::mg_wait(wait);
            if event < 0 { break; }
            mygoose::send_native(c, event);
            mygoose::build_frame(c, s, mygoose::mg_width(), mygoose::mg_height(), view);
            if mygoose::damage(c, cache) { mygoose::monitor_paint(c); }
        }
    }
    mygoose::mg_close();
}
