//! R1-2 / B2 — 插件死循环可打断 + 不泄漏线程。
//!
//! 覆盖评审项：
//! 1. 一个导出函数进入 `while(true){}` 死循环的插件，`call_export_with_timeout`
//!    在给定超时内返回 `Err`，且 `close()` 不阻塞；
//! 2. 同一插件连续 20 次超时调用，每次都快速返回 `Err`，且 `close()` 之后
//!    worker 线程回收，进程线程数不出现持续增长；
//! 3. 中断机制不会把中断位误置到正常调用上：普通插件连续调用仍然成功。
//!
//! 不使用网络、不依赖音频设备；临时目录用 `CARGO_TARGET_TMPDIR` + 进程 id +
//! 唯一样例名，测试结束后清理。

use jiyin_plugin::Plugin;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// 两个涉及线程数的测试串行执行，避免互相干扰线程基线。
static SERIAL: Mutex<()> = Mutex::new(());

/// 写出一个带 `spin()`（死循环）与 `quick()`（立刻返回 `{ok:true}`）的临时插件。
fn write_fixture(tag: &str, id: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "jiyin-plugin-interrupt-{tag}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("plugin.json"),
        format!(
            r#"{{
            "id": "{id}",
            "name": "Interruption Test",
            "main": "index.js"
        }}"#
        ),
    )
    .unwrap();
    std::fs::write(
        dir.join("index.js"),
        r#"
        export function spin() { while (true) {} }
        export function quick() { return { ok: true }; }
        "#,
    )
    .unwrap();
    dir
}

/// 每个测试独立的数据目录。
fn data_dir(tag: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "jiyin-plugin-interrupt-data-{tag}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// 当前进程的线程数；拿不到（非预期平台 / 快照失败）时返回 `None`，
/// 调用方应跳过线程计数断言，但仍保留其余断言。
fn process_thread_count() -> Option<usize> {
    #[cfg(windows)]
    {
        windows_thread_count()
    }
    #[cfg(not(windows))]
    {
        std::fs::read_dir("/proc/self/task")
            .ok()
            .map(|entries| entries.count())
    }
}

#[cfg(windows)]
#[repr(C)]
struct ThreadEntry32 {
    dw_size: u32,
    cnt_usage: u32,
    th32_thread_id: u32,
    th32_owner_process_id: u32,
    tp_base_pri: i32,
    tp_delta_pri: i32,
    dw_flags: u32,
}

#[cfg(windows)]
fn windows_thread_count() -> Option<usize> {
    #[link(name = "kernel32")]
    extern "system" {
        fn CreateToolhelp32Snapshot(dw_flags: u32, th32_process_id: u32) -> isize;
        fn Thread32First(h_snapshot: isize, lpte: *mut ThreadEntry32) -> i32;
        fn Thread32Next(h_snapshot: isize, lpte: *mut ThreadEntry32) -> i32;
        fn CloseHandle(h_object: isize) -> i32;
        fn GetCurrentProcessId() -> u32;
    }

    const TH32CS_SNAPTHREAD: u32 = 0x4;
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) };
    if snapshot == -1 {
        return None;
    }
    let pid = unsafe { GetCurrentProcessId() };
    let mut entry = ThreadEntry32 {
        dw_size: std::mem::size_of::<ThreadEntry32>() as u32,
        cnt_usage: 0,
        th32_thread_id: 0,
        th32_owner_process_id: 0,
        tp_base_pri: 0,
        tp_delta_pri: 0,
        dw_flags: 0,
    };
    let mut count = 0usize;
    let mut ok = unsafe { Thread32First(snapshot, &mut entry) };
    while ok != 0 {
        if entry.th32_owner_process_id == pid {
            count += 1;
        }
        ok = unsafe { Thread32Next(snapshot, &mut entry) };
    }
    unsafe { CloseHandle(snapshot) };
    Some(count)
}

/// R1-2 / B2-1：死循环插件在超时内被打断，返回带非空消息的错误，`close()` 立即返回。
#[test]
fn spin_loop_plugin_is_interrupted_on_timeout() {
    // 忽略前一个测试 panic 造成的锁中毒，避免连带失败。
    let _guard = SERIAL.lock().unwrap_or_else(|poison| poison.into_inner());
    let dir = write_fixture("spin", "spin-test");
    let data = data_dir("spin");

    let plugin = Plugin::load(&dir, &data).unwrap();

    let started = Instant::now();
    let result = plugin.call_export_with_timeout(
        "spin",
        None,
        Duration::from_millis(300),
    );
    let elapsed = started.elapsed();

    let Err(err) = result else {
        panic!("spin 死循环必须在超时后返回 Err，而不是一直阻塞");
    };
    assert!(
        elapsed < Duration::from_secs(5),
        "超时调用必须在 5 秒内返回，实际耗时 {elapsed:?}"
    );
    assert!(
        !err.to_string().trim().is_empty(),
        "错误消息必须非空"
    );

    // close() 不得在被打断的 worker 上长时间阻塞。
    let close_started = Instant::now();
    plugin.close();
    assert!(
        close_started.elapsed() < Duration::from_secs(2),
        "close() 必须立即返回，不能阻塞等待死循环退出"
    );

    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&data);
}

/// R1-2 / B2-2：连续 20 次超时调用全部快速失败，且线程不随调用次数泄漏。
#[test]
fn repeated_timeouts_do_not_leak_threads() {
    // 忽略前一个测试 panic 造成的锁中毒，避免连带失败。
    let _guard = SERIAL.lock().unwrap_or_else(|poison| poison.into_inner());
    let dir = write_fixture("leak", "spin-test-leak");
    let data = data_dir("leak");

    let plugin = Plugin::load(&dir, &data).unwrap();

    // 先做一次成功调用，把首次使用才启动的 worker 线程都拉起来，
    // 再以此稳态线程数作为对照基线，避免把启动线程误判为泄漏。
    let warm = plugin.call_export_with_timeout("quick", None, Duration::from_secs(2));
    assert!(warm.is_ok(), "预热的 quick 调用必须成功");
    let baseline = process_thread_count();

    let total_started = Instant::now();
    let mut slow_calls: Vec<(usize, Duration, bool)> = Vec::new();
    for i in 0usize..20 {
        // 150 / 225 / 300ms 三档交错，覆盖不同超时长度。
        let timeout = Duration::from_millis((150 + (i % 3) * 75) as u64);
        let started = Instant::now();
        let result = plugin.call_export_with_timeout("spin", None, timeout);
        let elapsed = started.elapsed();
        if elapsed >= Duration::from_secs(5) || result.is_ok() {
            slow_calls.push((i, elapsed, result.is_ok()));
        }
    }
    assert!(
        slow_calls.is_empty(),
        "20 次超时调用都必须在 5 秒内返回 Err，异常项：{slow_calls:?}"
    );
    assert!(
        total_started.elapsed() < Duration::from_secs(60),
        "20 次调用总耗时必须小于 60 秒"
    );

    plugin.close();

    // 轮询至多 3 秒，等待 worker 线程自行退出。
    let mut final_count = None;
    for _ in 0..30 {
        std::thread::sleep(Duration::from_millis(100));
        match process_thread_count() {
            Some(count) => {
                final_count = Some(count);
                if let Some(baseline) = baseline {
                    if count <= baseline + 2 {
                        break;
                    }
                } else {
                    break;
                }
            }
            None => break,
        }
    }
    if let (Some(baseline), Some(final_count)) = (baseline, final_count) {
        assert!(
            final_count <= baseline + 2,
            "worker 线程泄漏：基线 {baseline}，关闭后 {final_count}"
        );
    }

    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&data);
}

/// R1-2 / B2-3：中断机制不得把中断位误置到正常调用上；普通插件照常工作。
#[test]
fn normal_plugin_calls_still_work() {
    // 忽略前一个测试 panic 造成的锁中毒，避免连带失败。
    let _guard = SERIAL.lock().unwrap_or_else(|poison| poison.into_inner());
    let dir = write_fixture("quick", "quick-test");
    let data = data_dir("quick");

    let plugin = Plugin::load(&dir, &data).unwrap();

    // 独立实例连续 3 次带超时调用，结果都应是 {"ok": true}。
    for attempt in 0..3 {
        let answer = plugin
            .call_export_with_timeout("quick", None, Duration::from_secs(2))
            .unwrap_or_else(|err| {
                panic!("第 {attempt} 次 quick 调用必须成功: {err}")
            });
        let value: serde_json::Value = serde_json::from_str(&answer).unwrap();
        assert_eq!(value, serde_json::json!({"ok": true}));
    }

    // 默认超时通道的 call_export 同样保持可用。
    let answer = plugin.call_export("quick", None).expect("call_export 必须成功");
    let value: serde_json::Value = serde_json::from_str(&answer).unwrap();
    assert_eq!(value, serde_json::json!({"ok": true}));

    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&data);
}
