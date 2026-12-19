//! 全螢幕半透明滑鼠拖曳框選器（Win32 原生實作，支援多螢幕與 Esc 取消）。

use crate::models::Region;

/// 開啟覆蓋整個虛擬桌面的半透明框選層（阻塞直到拖曳完成或按 Esc 取消）。
#[cfg(windows)]
pub fn select_screen_region(prompt_text: &str) -> Option<Region> {
    use std::cell::RefCell;
    use std::mem::size_of;
    use std::ptr::{null, null_mut};

    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::{
        BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW, CreatePen,
        CreateSolidBrush, DeleteDC, DeleteObject, DrawTextW, EndPaint, FillRect, GetStockObject,
        InvalidateRect, Rectangle, SelectObject, SetBkMode, SetTextColor, UpdateWindow,
        CLEARTYPE_QUALITY,
        CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, DT_CENTER, DT_SINGLELINE, DT_VCENTER,
        FF_SWISS, FW_BOLD, NULL_BRUSH, OUT_DEFAULT_PRECIS, PAINTSTRUCT, PS_SOLID, SRCCOPY,
        TRANSPARENT,
    };
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        ReleaseCapture, SetCapture, VK_ESCAPE,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW,
        GetSystemMetrics, LoadCursorW, PostQuitMessage, RegisterClassExW,
        SetLayeredWindowAttributes, ShowWindow, TranslateMessage, UnregisterClassW,
        CS_HREDRAW, CS_VREDRAW, IDC_CROSS, LWA_ALPHA, MSG, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN,
        SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SW_SHOW, WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN,
        WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_PAINT, WNDCLASSEXW, WS_EX_LAYERED,
        WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
    };

    struct OverlayState {
        v_left: i32,
        v_top: i32,
        v_width: i32,
        v_height: i32,
        prompt: String,
        dragging: bool,
        start_x: i32,
        start_y: i32,
        cur_x: i32,
        cur_y: i32,
        result: Option<Region>,
    }

    thread_local! {
        static STATE: RefCell<Option<OverlayState>> = const { RefCell::new(None) };
    }

    fn to_wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    #[inline]
    fn rgb(r: u8, g: u8, b: u8) -> u32 {
        (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_ERASEBKGND => 1,
            WM_KEYDOWN => {
                if wparam as u16 == VK_ESCAPE {
                    STATE.with(|s| {
                        if let Some(st) = s.borrow_mut().as_mut() {
                            st.result = None;
                        }
                    });
                    DestroyWindow(hwnd);
                }
                0
            }
            WM_LBUTTONDOWN => {
                let x = (lparam & 0xFFFF) as i16 as i32;
                let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
                STATE.with(|s| {
                    if let Some(st) = s.borrow_mut().as_mut() {
                        st.dragging = true;
                        st.start_x = x;
                        st.start_y = y;
                        st.cur_x = x;
                        st.cur_y = y;
                    }
                });
                SetCapture(hwnd);
                InvalidateRect(hwnd, null(), 0);
                0
            }
            WM_MOUSEMOVE => {
                let x = (lparam & 0xFFFF) as i16 as i32;
                let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
                let mut need_repaint = false;
                STATE.with(|s| {
                    if let Some(st) = s.borrow_mut().as_mut() {
                        if st.dragging {
                            st.cur_x = x;
                            st.cur_y = y;
                            need_repaint = true;
                        }
                    }
                });
                if need_repaint {
                    InvalidateRect(hwnd, null(), 0);
                }
                0
            }
            WM_LBUTTONUP => {
                let x = (lparam & 0xFFFF) as i16 as i32;
                let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
                ReleaseCapture();
                STATE.with(|s| {
                    if let Some(st) = s.borrow_mut().as_mut() {
                        if st.dragging {
                            st.dragging = false;
                            let x0 = st.start_x.min(x);
                            let y0 = st.start_y.min(y);
                            let x1 = st.start_x.max(x);
                            let y1 = st.start_y.max(y);
                            let w = x1 - x0;
                            let h = y1 - y0;
                            if w >= 24 && h >= 24 {
                                st.result =
                                    Some(Region::new(st.v_left + x0, st.v_top + y0, w, h));
                            } else {
                                st.result = None;
                            }
                        }
                    }
                });
                DestroyWindow(hwnd);
                0
            }
            WM_PAINT => {
                let mut ps: PAINTSTRUCT = std::mem::zeroed();
                let hdc = BeginPaint(hwnd, &mut ps);

                STATE.with(|s| {
                    if let Some(st) = s.borrow().as_ref() {
                        let w = st.v_width;
                        let h = st.v_height;
                        let mem_dc = CreateCompatibleDC(hdc);
                        let mem_bmp = CreateCompatibleBitmap(hdc, w, h);
                        let old_bmp = SelectObject(mem_dc, mem_bmp);

                        // 深藍半透明背景
                        let bg_brush = CreateSolidBrush(rgb(11, 16, 32));
                        let full_rc = RECT {
                            left: 0,
                            top: 0,
                            right: w,
                            bottom: h,
                        };
                        FillRect(mem_dc, &full_rc, bg_brush);
                        DeleteObject(bg_brush);

                        // 頂部提示條
                        let bar_brush = CreateSolidBrush(rgb(15, 23, 42));
                        let mut bar_rc = RECT {
                            left: 0,
                            top: 0,
                            right: w,
                            bottom: 54,
                        };
                        FillRect(mem_dc, &bar_rc, bar_brush);
                        DeleteObject(bar_brush);

                        let font_name = to_wide("Microsoft JhengHei UI");
                        let font = CreateFontW(
                            24,
                            0,
                            0,
                            0,
                            FW_BOLD as i32,
                            0,
                            0,
                            0,
                            DEFAULT_CHARSET as u32,
                            OUT_DEFAULT_PRECIS as u32,
                            CLIP_DEFAULT_PRECIS as u32,
                            CLEARTYPE_QUALITY as u32,
                            (DEFAULT_PITCH | FF_SWISS) as u32,
                            font_name.as_ptr(),
                        );
                        let old_font = SelectObject(mem_dc, font);
                        SetBkMode(mem_dc, TRANSPARENT as i32);
                        SetTextColor(mem_dc, rgb(56, 189, 248));

                        let banner = to_wide(&format!(
                            "{}（按住左鍵拖曳框選，按 Esc 取消）",
                            st.prompt
                        ));
                        DrawTextW(
                            mem_dc,
                            banner.as_ptr(),
                            -1,
                            &mut bar_rc,
                            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                        );

                        // 拖曳中的選取框與尺寸文字
                        if st.dragging {
                            let x0 = st.start_x.min(st.cur_x);
                            let y0 = st.start_y.min(st.cur_y);
                            let x1 = st.start_x.max(st.cur_x);
                            let y1 = st.start_y.max(st.cur_y);

                            let fill_brush = CreateSolidBrush(rgb(2, 132, 199));
                            let sel_rc = RECT {
                                left: x0,
                                top: y0,
                                right: x1,
                                bottom: y1,
                            };
                            FillRect(mem_dc, &sel_rc, fill_brush);
                            DeleteObject(fill_brush);

                            let pen = CreatePen(PS_SOLID, 3, rgb(34, 211, 238));
                            let old_pen = SelectObject(mem_dc, pen);
                            let old_brush = SelectObject(mem_dc, GetStockObject(NULL_BRUSH));
                            Rectangle(mem_dc, x0, y0, x1, y1);
                            SelectObject(mem_dc, old_brush);
                            SelectObject(mem_dc, old_pen);
                            DeleteObject(pen);

                            let dim_text = to_wide(&format!("{} × {}", x1 - x0, y1 - y0));
                            let mut dim_rc = RECT {
                                left: x0 + 6,
                                top: (y0 - 30).max(58),
                                right: x0 + 220,
                                bottom: (y0 - 2).max(86),
                            };
                            SetTextColor(mem_dc, rgb(248, 250, 252));
                            DrawTextW(mem_dc, dim_text.as_ptr(), -1, &mut dim_rc, DT_SINGLELINE);
                        }

                        SelectObject(mem_dc, old_font);
                        DeleteObject(font);

                        BitBlt(hdc, 0, 0, w, h, mem_dc, 0, 0, SRCCOPY);
                        SelectObject(mem_dc, old_bmp);
                        DeleteObject(mem_bmp);
                        DeleteDC(mem_dc);
                    }
                });

                EndPaint(hwnd, &ps);
                0
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    unsafe {
        let v_left = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let v_top = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let v_width = GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1);
        let v_height = GetSystemMetrics(SM_CYVIRTUALSCREEN).max(1);

        STATE.with(|s| {
            *s.borrow_mut() = Some(OverlayState {
                v_left,
                v_top,
                v_width,
                v_height,
                prompt: prompt_text.to_string(),
                dragging: false,
                start_x: 0,
                start_y: 0,
                cur_x: 0,
                cur_y: 0,
                result: None,
            });
        });

        let class_name = to_wide("BlockBlastRegionSelectorOverlay");
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: null_mut(),
            hIcon: null_mut(),
            hCursor: LoadCursorW(null_mut(), IDC_CROSS),
            hbrBackground: null_mut(),
            lpszMenuName: null(),
            lpszClassName: class_name.as_ptr(),
            hIconSm: null_mut(),
        };
        RegisterClassExW(&wc);

        let title = to_wide("框選區域");
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_LAYERED | WS_EX_TOOLWINDOW,
            class_name.as_ptr(),
            title.as_ptr(),
            WS_POPUP | WS_VISIBLE,
            v_left,
            v_top,
            v_width,
            v_height,
            null_mut(),
            null_mut(),
            null_mut(),
            null_mut(),
        );

        if !hwnd.is_null() {
            // 約 34% 不透明，清晰看見底層遊戲畫面
            SetLayeredWindowAttributes(hwnd, 0, 88, LWA_ALPHA);
            ShowWindow(hwnd, SW_SHOW);
            UpdateWindow(hwnd);

            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        UnregisterClassW(class_name.as_ptr(), null_mut());
        STATE.with(|s| s.borrow_mut().take().and_then(|st| st.result))
    }
}

#[cfg(not(windows))]
pub fn select_screen_region(_prompt_text: &str) -> Option<Region> {
    None
}
