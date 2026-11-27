//! A tiny "game" for testing Session Mode and Stutter Detective without a real game.
//!
//! fake_game [--hitch-every <s>=5] [--hitch-ms <ms>=80] [--seconds <n>=0 (forever)] [--disk-hog]
//!
//! Normal mode: a window with a D3D11 flip-model swap chain, presenting at ~60 fps, with a
//! scripted hitch (a long frame) every `--hitch-every` seconds.
//! `--disk-hog`: no window; every 10 s writes and flushes 256 MB to a temp file, then deletes it.

use std::io::Write;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HMODULE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext,
    ID3D11RenderTargetView, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, DXGI_PRESENT, DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_EFFECT_FLIP_DISCARD, DXGI_USAGE_RENDER_TARGET_OUTPUT,
    IDXGIFactory2, IDXGISwapChain1,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CS_HREDRAW, CS_VREDRAW, CW_USEDEFAULT, CreateWindowExW, DefWindowProcW, DispatchMessageW, MSG, PM_REMOVE,
    PeekMessageW, PostQuitMessage, RegisterClassW, SW_SHOW, SetForegroundWindow, ShowWindow, TranslateMessage,
    WINDOW_EX_STYLE, WM_DESTROY, WM_QUIT, WNDCLASSW, WS_OVERLAPPEDWINDOW,
};
use windows::core::w;

fn arg<T: std::str::FromStr>(args: &[String], name: &str, default: T) -> T {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).and_then(|s| s.parse().ok()).unwrap_or(default)
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_DESTROY {
        // SAFETY: plain FFI call on the window thread.
        unsafe { PostQuitMessage(0) };
        return LRESULT(0);
    }
    // SAFETY: default handling for everything else.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn disk_hog(seconds: u64) {
    let path = std::env::temp_dir().join("framedoctor_disk_hog.bin");
    let chunk = vec![0x5au8; 4 * 1024 * 1024];
    let start = Instant::now();
    println!("disk hog: pid {}", std::process::id());
    while seconds == 0 || start.elapsed().as_secs() < seconds {
        std::thread::sleep(Duration::from_secs(10));
        let t = Instant::now();
        if let Ok(mut f) = std::fs::File::create(&path) {
            for _ in 0..64 {
                let _ = f.write_all(&chunk);
            }
            let _ = f.sync_all();
        }
        let _ = std::fs::remove_file(&path);
        println!("disk hog: wrote 256 MB in {:?}", t.elapsed());
    }
}

fn main() -> windows::core::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let seconds: u64 = arg(&args, "--seconds", 0);
    if args.iter().any(|a| a == "--disk-hog") {
        disk_hog(seconds);
        return Ok(());
    }
    let hitch_every: f64 = arg(&args, "--hitch-every", 5.0);
    let hitch_ms: u64 = arg(&args, "--hitch-ms", 80);

    // SAFETY: standard Win32 window + D3D11 setup; every COM object is released on drop.
    unsafe {
        let instance: HMODULE = GetModuleHandleW(None)?;
        let class = w!("FrameDoctorFakeGame");
        let wc = WNDCLASSW { style: CS_HREDRAW | CS_VREDRAW, lpfnWndProc: Some(wndproc), hInstance: instance.into(), lpszClassName: class, ..Default::default() };
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class,
            w!("FrameDoctor fake game"),
            WS_OVERLAPPEDWINDOW,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            1280,
            720,
            None,
            None,
            Some(instance.into()),
            None,
        )?;
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);

        let mut device: Option<ID3D11Device> = None;
        let mut context: Option<ID3D11DeviceContext> = None;
        D3D11CreateDevice(None, D3D_DRIVER_TYPE_HARDWARE, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut device), None, Some(&mut context))?;
        let (device, context) = (device.unwrap(), context.unwrap());
        let factory: IDXGIFactory2 = CreateDXGIFactory1()?;
        let desc = DXGI_SWAP_CHAIN_DESC1 {
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
            ..Default::default()
        };
        let swap: IDXGISwapChain1 = factory.CreateSwapChainForHwnd(&device, hwnd, &desc, None, None)?;
        let back: ID3D11Texture2D = swap.GetBuffer(0)?;
        let mut rtv: Option<ID3D11RenderTargetView> = None;
        device.CreateRenderTargetView(&back, None, Some(&mut rtv))?;
        let rtv = rtv.unwrap();

        println!("fake game: pid {} (hitch {hitch_ms} ms every {hitch_every} s)", std::process::id());
        let frame = Duration::from_micros(16_667);
        let start = Instant::now();
        let mut next_hitch = hitch_every;
        let mut msg = MSG::default();
        'outer: loop {
            let t0 = Instant::now();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_QUIT {
                    break 'outer;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            let elapsed = start.elapsed().as_secs_f64();
            if seconds > 0 && elapsed >= seconds as f64 {
                break;
            }
            let shade = (elapsed.sin() * 0.5 + 0.5) as f32;
            context.ClearRenderTargetView(&rtv, &[0.1, shade * 0.6, 0.3, 1.0]);
            if hitch_every > 0.0 && elapsed >= next_hitch {
                std::thread::sleep(Duration::from_millis(hitch_ms));
                next_hitch += hitch_every;
            }
            let _ = swap.Present(0, DXGI_PRESENT(0));
            if let Some(rest) = frame.checked_sub(t0.elapsed()) {
                std::thread::sleep(rest);
            }
        }
    }
    Ok(())
}
