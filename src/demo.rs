//! Fixed values for reproducible frames.

use crate::snapshot::*;

const GB: u64 = 1 << 30;

/// The simulated values of the original MacTR. It picks the core loads and the
/// charts at random; these are the ones in its reference image.
pub fn monitor() -> Snapshot {
    let flows = |input: &[f64], output: &[f64]| {
        input.iter().zip(output).map(|(&input, &output)| Flow { input, output }).collect()
    };
    let drive = |name: &str, total, free| Volume { name: name.into(), mounted: true, total, free };
    let [received, sent, read, written] = &CHARTS;
    Snapshot {
        cpu: Cpu {
            per_core: [92, 62, 29, 57, 10, 33, 40, 62, 62, 13, 14, 46].map(f64::from).to_vec(),
            performance_cores: 10,
            saturated: Vec::new(),
            total: 43.1,
            load: [3.5, 4.2, 3.8],
        },
        gpu: Gpu {
            cores: 30,
            device: 12,
            renderer: 8,
            tiler: 5,
            memory_used: 1280 << 20,
            memory_allocated: 2560 << 20,
        },
        memory: Memory {
            installed: 32 * GB,
            total: 32 * GB,
            active: 8 * GB,
            wired: 4 * GB,
            compressed: 2 * GB,
            available: 18 * GB,
            pressure: 1,
            swap: Some(Swap { used: GB / 2, flow: Flow { input: 5e6, output: 12e6 } }),
        },
        disk: Disk {
            root: drive("Macintosh HD", 1_000_000_000_000, 580_000_000_000),
            external: None,
            flow: Flow { input: 15e6, output: 8e6 },
        },
        network: Flow { input: 2.5e6, output: 350e3 },
        system: System {
            uptime_seconds: 86400 + 7200 + 1800,
            processes: 412,
            cpu_temperature: Some(52.0),
            battery: Some(Battery { percent: 85, charging: false }),
            own_cpu: 1.8,
            own_share: Some(4.0),
            own_memory: 92 << 20,
        },
        history: History {
            network: flows(received, sent),
            // The image is older than the swap chart
            swap: flows(written, read),
            disk: flows(read, written),
        },
        ..Snapshot::default()
    }
}

/// `monitor` with a second drive, like MacTR's `--external`.
pub fn monitor_with_external_disk() -> Snapshot {
    let mut s = monitor();
    let volume = Volume { name: "Extender".into(), mounted: true, total: 500_000_000_000, free: 390_000_000_000 };
    let flows = [Flow { input: 12.4e6, output: 7.1e6 }, Flow { input: 2.6e6, output: 0.9e6 }];
    s.disk.external = Some((volume, Some(flows)));
    s
}

/// The showcase data of m1ng-li's version, whose cores wave with time. Its
/// reference images were made from it.
pub fn agents(now: &Now) -> Snapshot {
    let per_core: Vec<f64> =
        (0..10).map(|i| 25.0 + 55.0 * (0.5 + 0.5 * (now.epoch * 1.3 + i as f64 * 0.9).sin())).collect();
    let agent = |input, output, ago, project: &str, message: &str, current, total| Agent {
        available: true,
        input_tokens: input,
        output_tokens: output,
        seconds_since_active: Some(ago),
        project: Some(project.into()),
        message: Some(message.into()),
        step: Some(Step { current, total }),
        working: true,
        ..Agent::default()
    };
    let claude = "已完成 AI Agents 面板的三项优化，改动集中在两个文件：\n\n\
        | 文件 | 改动 |\n|---|---|\n\
        | Collector | 解析消息与待办 |\n| Renderer | 表格化排版 |";
    let codex = "已完成部署，四个服务全部推送到 `main`：\n\n\
        | 服务 | 提交 | 文件 |\n|---|---|---:|\n\
        | `api-gateway` | `a4872c56` | 24 |\n| `auth-service` | `4d6934de` | 10 |\n\
        | `web-client` | `9b0e17aa` | 32 |\n| `job-worker` | `ac02bea6` | 88 |";
    Snapshot {
        cpu: Cpu {
            total: per_core.iter().sum::<f64>() / 10.0,
            per_core,
            performance_cores: 8,
            load: [3.5, 4.2, 3.8],
            ..Cpu::default()
        },
        memory: Memory {
            installed: 32 * GB,
            total: 32 * GB,
            active: 9 * GB,
            wired: 3 * GB,
            compressed: 2 * GB,
            available: 18 * GB,
            pressure: 1,
            ..Memory::default()
        },
        system: System {
            uptime_seconds: 27 * 3600 + 3 * 60,
            processes: 612,
            cpu_temperature: Some(52.0),
            ..System::default()
        },
        claude: agent(48_300_000, 512_000, 3, "MacTR", claude, 3, 4),
        codex: Agent {
            // MacTR computes the reset a moment before it draws the frame
            quota: Some(Quota { used_percent: 57.0, resets_at: Some(now.epoch + 6.0 * 86400.0 - 0.001) }),
            ..agent(60_100_000, 375_000, 6, "web-service", codex, 4, 6)
        },
        ..Snapshot::default()
    }
}

/// The heights of the chart bars in the reference image, in pixels: network
/// received and sent, disk read and written.
#[rustfmt::skip]
const CHARTS: [[f64; 60]; 4] = [
    [
        24.3, 19.5, 20.1, 12.2, 14.5, 15.8, 3.3, 12.9, 26.5, 23.2, 7.9, 6.7, 16.0, 17.7, 7.0, 5.8, 8.0, 3.8, 14.2, 16.6,
        19.0, 6.7, 12.3, 17.4, 17.0, 11.4, 12.4, 7.7, 16.5, 24.8, 8.2, 21.6, 15.7, 13.3, 25.5, 26.6, 13.9, 19.9, 17.4, 13.6,
        25.1, 27.0, 15.1, 8.1, 25.2, 10.6, 4.9, 8.2, 19.0, 20.9, 18.2, 17.2, 12.1, 12.0, 18.4, 18.7, 23.7, 11.0, 13.0, 25.6,
    ],
    [
        3.8, 2.9, 3.0, 1.6, 3.0, 1.9, 4.3, 0.8, 3.7, 2.0, 1.2, 2.1, 3.7, 1.4, 1.3, 1.5, 3.5, 2.2, 0.9, 1.5,
        3.9, 4.1, 4.3, 3.9, 2.8, 1.6, 0.9, 3.0, 2.9, 3.2, 1.9, 2.9, 4.3, 3.5, 1.9, 1.2, 4.2, 1.0, 2.4, 2.1,
        3.9, 4.3, 1.7, 4.1, 3.4, 2.1, 0.8, 3.1, 2.3, 1.1, 1.7, 4.3, 1.1, 3.9, 1.8, 1.8, 2.5, 1.2, 0.9, 4.2,
    ],
    [
        8.2, 25.4, 26.1, 26.8, 2.0, 22.5, 23.6, 7.3, 19.4, 20.7, 2.9, 25.2, 14.1, 15.7, 11.2, 18.6, 2.1, 15.0, 12.2, 14.3,
        16.9, 2.2, 15.5, 17.3, 26.0, 16.1, 21.6, 22.3, 9.1, 23.6, 23.0, 23.5, 24.0, 14.4, 23.1, 13.1, 11.0, 21.5, 6.4, 12.5,
        25.6, 19.2, 7.7, 14.2, 3.1, 26.4, 26.7, 20.0, 2.7, 26.5, 27.0, 16.4, 23.1, 3.2, 25.8, 3.1, 26.3, 5.4, 20.1, 21.0,
    ],
    [
        12.9, 4.9, 3.0, 1.1, 9.4, 2.8, 12.3, 1.5, 11.6, 3.9, 12.4, 5.7, 6.8, 13.3, 5.5, 5.4, 9.4, 12.4, 8.9, 4.7,
        11.0, 11.7, 5.0, 7.0, 8.6, 8.2, 13.5, 6.0, 9.3, 1.5, 7.1, 4.7, 2.7, 11.3, 8.3, 1.1, 7.1, 7.5, 11.3, 12.6,
        12.0, 6.1, 9.3, 5.9, 12.8, 4.0, 7.2, 2.2, 4.3, 11.0, 1.6, 10.3, 10.9, 8.9, 11.0, 10.9, 2.4, 11.5, 4.9, 11.6,
    ],
];
