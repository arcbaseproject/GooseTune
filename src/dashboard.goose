fn reading(c: mygoose::Context&, value: f64, format: i32, size: f32 = 18.0) {
    if value < 0.0 { mygoose::text(c, "Unavailable", mygoose::TextOptions { color: c.theme.muted }); }
    else { mygoose::monitor_number(c, value, format, size, c.theme.text); }
}
fn utilization_history(c: mygoose::Context&, series: i32, width: f32) {
    let accent = c.theme.accent;
    let grid = c.theme.border;
    mygoose_graphics::canvas(c, width, 74.0, "utilization-history") { painter =>
        for tick: i32 in 3 {
            let y = 5.0 + tick * 32.0;
            mygoose_graphics::line(painter, 0.0, y, width, y, mygoose_graphics::Brush { color: grid, width: 1.0 });
        }
        var previous: f32 = -1.0;
        for bucket: i32 in 60 {
            let value = mygoose::mon_history(series, bucket, 60, 60) as! f32;
            if previous >= 0.0 && value >= 0.0 {
                mygoose_graphics::line(painter, (bucket - 1) * width / 59.0, 69.0 - previous * 0.64, bucket * width / 59.0, 69.0 - value * 0.64, mygoose_graphics::Brush { color: accent, width: 2.0 });
            }
            previous = value;
        }
    };
}
fn overview_card(s: App&, c: mygoose::Context&, i: i32, width: f32) {
    let names: const u8[:][6] = ["Processor", "Physical memory", "Graphics", "Storage", "Network", "Swap"];
    let ready = mygoose::mon_history_count() > 0;
    mygoose::column(c, mygoose::Box { width: width, height: if i < 2 { 206.0 } else { 156.0 }, padding: 16.0, gap: 7.0, radius: 14.0, background: c.theme.surface, clip: true }) {
        mygoose::text(c, names[i], mygoose::TextOptions { color: c.theme.accent, bold: true });
        match i {
            0 => {
                if ready { reading(c, mygoose::mon_value(0), 3, 26.0); } else { mygoose::text(c, "Measuring…"); }
                mygoose::row(c, mygoose::Box { gap: 5.0 }) {
                    if s.readings[0] >= 0.0 { reading(c, s.readings[0] / 1000, 0, 12.0); mygoose::text(c, "MHz"); }
                    if s.readings[1] >= 0.0 { reading(c, (s.readings[1] / 1000) * (if s.fahrenheit { 1.8 } else { 1.0 }) + (if s.fahrenheit { 32.0 } else { 0.0 }), 0, 12.0); mygoose::text(c, if s.fahrenheit { "°F" } else { "°C" }); }
                };
                utilization_history(c, 0, width - 32.0);
            },
            1 => {
                reading(c, mygoose::mon_value(3), 1, 26.0);
                mygoose::row(c, mygoose::Box { gap: 6.0 }) { mygoose::text(c, "Available"); reading(c, mygoose::mon_value(5), 1, 13.0); };
                utilization_history(c, 1, width - 32.0);
            },
            2 => {
                reading(c, s.readings[2], 3, 26.0);
                mygoose::row(c, mygoose::Box { gap: 6.0 }) { mygoose::text(c, "VRAM used"); reading(c, s.readings[4], 1, 13.0); };
                if s.readings[3] >= 0.0 { mygoose::row(c, mygoose::Box { gap: 6.0 }) { reading(c, (s.readings[3] / 1000) * (if s.fahrenheit { 1.8 } else { 1.0 }) + (if s.fahrenheit { 32.0 } else { 0.0 }), 0); mygoose::text(c, if s.fahrenheit { "°F" } else { "°C" }); }; }
            },
            3, 4 => {
                let disk = i == 3;
                if ready && mygoose::mon_value(if disk { 21 } else { 22 }) > 0.0 {
                    reading(c, mygoose::mon_value(if disk { 9 } else { 13 }), 2, 26.0);
                    mygoose::text(c, if disk { "Read throughput" } else { "Download throughput" });
                    mygoose::row(c, mygoose::Box { gap: 6.0 }) { mygoose::text(c, if disk { "Write" } else { "Upload" }); reading(c, mygoose::mon_value(if disk { 10 } else { 14 }), 2, 13.0); };
                    mygoose::monitor_graph(c, if disk { 2 } else { 4 }, width - 32.0, 32.0, c.theme.accent, 60, false, if disk { 3 } else { 5 });
                } else { mygoose::text(c, if ready { "Unavailable" } else { "Measuring…" }); }
            },
            _ => {
                reading(c, tune::gt_live_metric(0), 1, 26.0);
                mygoose::row(c, mygoose::Box { gap: 6.0 }) { mygoose::text(c, "Capacity"); reading(c, tune::gt_live_metric(1), 1, 13.0); };
            },
        }
    };
}
fn overview(s: App&, c: mygoose::Context&, width: f32) {
    let area = mygoose::begin_scroll_area(c, s.overview_scroll, mygoose::Box { width: width, height: max(100.0, c.height - 75.0) }, mygoose::ScrollAreaOptions { key: "overview" });
    let columns: i32 = if area.width >= 500.0 { 2 } else { 1 };
    let card_width = (area.width - (columns - 1) * 12.0) / columns;
    mygoose::column(c, mygoose::Box { width: area.width, gap: 12.0 }) {
        for row: i32 in 6 / columns {
            mygoose::row(c, mygoose::Box { gap: 12.0 }) {
                for col: i32 in columns { overview_card(s, c, row * columns + col, card_width); }
            };
        }
        mygoose::column(c, mygoose::Box { width: area.width, padding: 16.0, gap: 8.0, background: c.theme.surface, radius: 14.0 }) {
            mygoose::text(c, mygoose::mon_info(1), mygoose::TextOptions { bold: true });
            mygoose::text(c, mygoose::mon_info(2));
            if s.distro_len > 0 { mygoose::text(c, s.distro[..s.distro_len]); }
            if s.desktop_len > 0 { mygoose::text(c, s.desktop[..s.desktop_len]); }
            attribute(c, "Platform profile", "/sys/firmware/acpi/platform_profile");
            mygoose::row(c, mygoose::Box { gap: 8.0 }) { mygoose::text(c, "Uptime"); reading(c, mygoose::mon_value(17), 4, 14.0); };
        };
    };
    mygoose::end_scroll_area(c, s.overview_scroll, area);
}
