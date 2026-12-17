//! Drawing over a swap chain that presents from a queue other than the
//! game's, as with frame generation (DLSS's and FSR's own swap chains do).
#![cfg(windows)]

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows_sys::Win32::UI::WindowsAndMessaging::{CreateWindowExW, WS_POPUP, WS_VISIBLE};

fn interface() -> sixm_egui::Frame {
    use sixm_egui::egui;
    let context = egui::Context::default();
    let output = context.run_ui(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(256.0, 256.0),
            )),
            ..Default::default()
        },
        |ui| {
            ui.heading("FasterMP is loaded");
        },
    );
    let pixels_per_point = output.pixels_per_point;
    sixm_egui::Frame {
        primitives: context.tessellate(output.shapes, pixels_per_point),
        textures: output.textures_delta,
        pixels_per_point,
    }
}

#[test]
fn drawing_over_a_frame_generators_swap_chain_keeps_the_device() {
    // SAFETY: a window and D3D12 objects of the test's own.
    unsafe {
        let mut device: Option<ID3D12Device> = None;
        if D3D12CreateDevice(None, D3D_FEATURE_LEVEL_11_0, &mut device).is_err() {
            return; // No graphics card here.
        }
        let device = device.unwrap();
        let queue = || {
            device
                .CreateCommandQueue::<ID3D12CommandQueue>(&D3D12_COMMAND_QUEUE_DESC {
                    Type: D3D12_COMMAND_LIST_TYPE_DIRECT,
                    ..Default::default()
                })
                .unwrap()
        };
        let (game, presenting) = (queue(), queue());
        if let Err(e) = sixm_egui::install() {
            println!("XX not hooked: {e}");
            return;
        }
        let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
        let window = CreateWindowExW(
            0,
            class.as_ptr(),
            class.as_ptr(),
            WS_POPUP | WS_VISIBLE,
            0,
            0,
            256,
            256,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        );
        let factory: IDXGIFactory2 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).unwrap();
        let desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: 256,
            Height: 256,
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 3,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
            ..Default::default()
        };
        let chain = factory
            .CreateSwapChainForHwnd(&presenting, HWND(window), &desc, None, None)
            .unwrap();
        let mut frame = Some(interface());
        for i in 0..120 {
            // The game's work, then the generator's present.
            game.ExecuteCommandLists(&[]);
            if let Some(f) = frame.take() {
                sixm_egui::submit(f);
            }
            let shown = chain.Present(1, DXGI_PRESENT(0));
            let gone = device.GetDeviceRemovedReason();
            if shown.is_err() || gone.is_err() {
                panic!(
                    "frame {i}: present {shown:?}, device {gone:?}, {:?}",
                    sixm_egui::status()
                );
            }
        }
        let status = sixm_egui::status();
        println!("XX {status:?}");
        assert!(status.drawn > 100 && status.error.is_none(), "{status:?}");
        sixm_egui::uninstall();
    }
}
