fn main() {
    var s = App {}; var c = mygoose::Context {};
    assert(tune::gt_sampler_open()); assert(tune::gt_sampler_request(true));
    var sample: i32 = 0;
    while sample == 0 { sleep_ms(5); sample = tune::gt_sampler_take(); }
    assert(sample == 1); s.sampled = true;
    mygoose::headless_open(1140, 800);
    for i: i32 in 23 {
        s.monitor.page = i;
        mygoose::build_frame(c, s, 1140.0, 800.0, view);
        assert(c.count > 14);
        mygoose::monitor_paint(c);
    }
    tune::gt_sampler_close(); tune::gt_stop(); mygoose::mon_close(); mygoose::mg_close();
    print("Rendered all GooseTune pages");
}
