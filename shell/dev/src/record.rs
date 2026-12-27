// Видео скрытого стола для README (tools/readme-media.sh): кадры вывода через wlr-screencopy сырыми байтами RGB
// в stdout, ровно FPS в секунду (опоздал кадр — прошлый повторяется), пока открыт stdin.
//   yami-dev record FPS        первая строка stderr: «ШxВ»; дальше только кадры

use std::io::{Read, Write};
use std::os::fd::AsFd;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use wayland_client::globals::{registry_queue_init, GlobalListContents};
use wayland_client::protocol::{wl_buffer, wl_output, wl_registry, wl_shm, wl_shm_pool};
use wayland_client::{delegate_noop, Connection, Dispatch, QueueHandle, WEnum};
use wayland_protocols_wlr::screencopy::v1::client::{zwlr_screencopy_frame_v1 as frame, zwlr_screencopy_manager_v1 as copy};

#[derive(Default)]
struct S {
    /// ширина, высота, байт в строке
    size: Option<(u32, u32, u32)>,
    format: Option<wl_shm::Format>,
    /// кадр готов (или не вышел)
    done: Option<bool>,
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for S {
    fn event(_: &mut Self, _: &wl_registry::WlRegistry, _: wl_registry::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
}
delegate_noop!(S: ignore wl_shm::WlShm);
delegate_noop!(S: ignore wl_output::WlOutput);
delegate_noop!(S: ignore wl_buffer::WlBuffer);
delegate_noop!(S: wl_shm_pool::WlShmPool);
delegate_noop!(S: copy::ZwlrScreencopyManagerV1);

impl Dispatch<frame::ZwlrScreencopyFrameV1, ()> for S {
    fn event(s: &mut Self, _: &frame::ZwlrScreencopyFrameV1, e: frame::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match e {
            frame::Event::Buffer { format: WEnum::Value(f), width, height, stride } => {
                s.format = Some(f);
                s.size = Some((width, height, stride));
            }
            frame::Event::Ready { .. } => s.done = Some(true),
            frame::Event::Failed => s.done = Some(false),
            _ => {}
        }
    }
}

pub fn run(args: &[String]) -> i32 {
    let Some(fps) = args.first().and_then(|a| a.parse::<u32>().ok()).filter(|f| (1..=240).contains(f)) else {
        eprintln!("yami-dev record: FPS (1..240); frames go to stdout until stdin closes");
        return 2;
    };
    match record(fps) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("yami-dev record: {e}");
            1
        }
    }
}

fn record(fps: u32) -> Result<(), Box<dyn std::error::Error>> {
    let conn = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init::<S>(&conn)?;
    let qh = queue.handle();
    let output: wl_output::WlOutput = globals.bind(&qh, 1..=4, ())?;
    let shm: wl_shm::WlShm = globals.bind(&qh, 1..=1, ())?;
    let mgr: copy::ZwlrScreencopyManagerV1 = globals.bind(&qh, 1..=3, ())?;
    let mut s = S::default();

    // размер и формат называет сам первый кадр
    let probe = mgr.capture_output(1, &output, &qh, ());
    queue.roundtrip(&mut s)?;
    probe.destroy();
    let (w, h, stride) = s.size.ok_or("the compositor offered no frame")?;
    let format = s.format.ok_or("no shared memory format")?;
    // имена форматов — от старшего байта к младшему: Bgr888 лежит в памяти как R, G, B, Xrgb8888 — как B, G, R, x
    let (cell, [r, g, b]) = match format {
        wl_shm::Format::Bgr888 => (3, [0, 1, 2]),
        wl_shm::Format::Rgb888 => (3, [2, 1, 0]),
        wl_shm::Format::Xrgb8888 | wl_shm::Format::Argb8888 => (4, [2, 1, 0]),
        wl_shm::Format::Xbgr8888 | wl_shm::Format::Abgr8888 => (4, [0, 1, 2]),
        f => return Err(format!("unexpected pixel format {f:?}").into()),
    };
    let len = stride as usize * h as usize;
    // SAFETY: имя — постоянная строка с нулём; дескриптор сразу во владении File
    let file = unsafe { <std::fs::File as std::os::fd::FromRawFd>::from_raw_fd(libc::memfd_create(c"frame".as_ptr(), 0)) };
    file.set_len(len as u64)?;
    let pool = shm.create_pool(file.as_fd(), len as i32, &qh, ());
    let buffer = pool.create_buffer(0, w as i32, h as i32, stride as i32, format, &qh, ());
    eprintln!("{w}x{h}");

    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    std::thread::spawn(move || {
        let _ = std::io::stdin().read_to_end(&mut Vec::new());
        flag.store(true, Ordering::Relaxed);
    });

    let mut out = std::io::stdout().lock();
    let mut shot = vec![0u8; len];
    let mut rgb = vec![0u8; w as usize * h as usize * 3];
    let (t0, mut sent, mut taken) = (Instant::now(), 0u64, 0u64);
    while !stop.load(Ordering::Relaxed) {
        s.done = None;
        let f = mgr.capture_output(1, &output, &qh, ());
        f.copy(&buffer);
        while s.done.is_none() {
            queue.blocking_dispatch(&mut s)?;
        }
        f.destroy();
        if s.done == Some(true) {
            std::os::unix::fs::FileExt::read_exact_at(&file, &mut shot, 0)?;
            for (line, to) in shot.chunks_exact(stride as usize).zip(rgb.chunks_exact_mut(w as usize * 3)) {
                for (p, q) in line.chunks_exact(cell).zip(to.as_chunks_mut::<3>().0) {
                    *q = [p[r], p[g], p[b]];
                }
            }
            taken += 1;
        }
        // сколько кадров должно быть к этому моменту: недостающие — копии последнего
        let due = (t0.elapsed().as_secs_f64() * fps as f64) as u64 + 1;
        while sent < due {
            out.write_all(&rgb)?;
            sent += 1;
        }
        let next = t0 + Duration::from_secs_f64(sent as f64 / fps as f64);
        std::thread::sleep(next.saturating_duration_since(Instant::now()));
    }
    out.flush()?;
    eprintln!("{taken} captured, {sent} written");
    Ok(())
}
