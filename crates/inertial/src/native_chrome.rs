use cef::Rect;
use std::cell::RefCell;
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
    Graphics::{Dwm::*, Gdi::*},
    UI::WindowsAndMessaging::*,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Region {
    pub card: [i32; 5],
    pub holes: Vec<[i32; 5]>,
}

fn pixels(rect: &Rect, origin: &Rect, radius: i32, scale: f32) -> [i32; 5] {
    let px = |n: i32| (n as f32 * scale).round() as i32;
    let x = px(rect.x - origin.x);
    let y = px(rect.y - origin.y);
    let right = px(rect.x + rect.width - origin.x);
    let bottom = px(rect.y + rect.height - origin.y);
    [
        x,
        y,
        right,
        bottom,
        px(radius.max(0)).min((right - x).min(bottom - y) / 2),
    ]
}

impl Region {
    pub fn new(bounds: &Rect, radius: i32, holes: &[(Rect, i32)], scale: f32) -> Self {
        let card = pixels(bounds, bounds, radius, scale);
        let holes = holes
            .iter()
            .filter(|(h, _)| {
                h.x < bounds.x + bounds.width
                    && h.x + h.width > bounds.x
                    && h.y < bounds.y + bounds.height
                    && h.y + h.height > bounds.y
            })
            .map(|(h, r)| pixels(h, bounds, *r, scale))
            .collect();
        Self { card, holes }
    }

    pub unsafe fn apply(&self, window: HWND) -> bool {
        let shape = |r: &[i32; 5]| {
            if r[4] == 0 {
                CreateRectRgn(r[0], r[1], r[2], r[3])
            } else {
                CreateRoundRectRgn(r[0], r[1], r[2] + 1, r[3] + 1, r[4] * 2, r[4] * 2)
            }
        };
        let region = shape(&self.card);
        if region.is_null() {
            return false;
        }
        for hole in &self.holes {
            let cut = shape(hole);
            if cut.is_null() {
                DeleteObject(region);
                return false;
            }
            let result = CombineRgn(region, region, cut, RGN_DIFF);
            DeleteObject(cut);
            if result == ERROR {
                DeleteObject(region);
                return false;
            }
        }
        if SetWindowRgn(window, region, 1) == 0 {
            DeleteObject(region);
            return false;
        }
        true
    }
}

pub fn gap_rects(rect: &Rect, panes: Vec<Rect>, gap: i32) -> Vec<Rect> {
    let lo = gap.max(0) / 2;
    let hi = gap.max(0) - lo;
    panes
        .into_iter()
        .map(|p| {
            let left = if p.x > rect.x { hi } else { 0 };
            let top = if p.y > rect.y { hi } else { 0 };
            let right = if p.x + p.width < rect.x + rect.width {
                lo
            } else {
                0
            };
            let bottom = if p.y + p.height < rect.y + rect.height {
                lo
            } else {
                0
            };
            Rect {
                x: p.x + left,
                y: p.y + top,
                width: (p.width - left - right).max(1),
                height: (p.height - top - bottom).max(1),
            }
        })
        .collect()
}

#[derive(Default)]
struct Frame {
    original: WNDPROC,
    max_button: Option<Rect>,
    scale: f32,
}
thread_local! { static FRAME: RefCell<Frame> = RefCell::new(Frame::default()); }

pub unsafe fn install(window: HWND) {
    let original = SetWindowLongPtrW(window, GWLP_WNDPROC, procedure as *const () as isize);
    FRAME.with(|f| f.borrow_mut().original = std::mem::transmute::<isize, WNDPROC>(original));
    let corner: u32 = DWMWCP_ROUND as u32;
    DwmSetWindowAttribute(
        window,
        DWMWA_WINDOW_CORNER_PREFERENCE as u32,
        (&corner as *const u32).cast(),
        4,
    );
}

pub fn layout(rect: Option<Rect>, scale: f32) {
    FRAME.with(|f| {
        let mut f = f.borrow_mut();
        f.max_button = rect;
        f.scale = scale;
    });
}

unsafe extern "system" fn procedure(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let (original, max_button, scale) = FRAME.with(|f| {
        let f = f.borrow();
        (f.original, f.max_button.clone(), f.scale)
    });
    if message == WM_NCCALCSIZE && w != 0 && IsZoomed(window) != 0 {
        let bounds = &mut (*(l as *mut NCCALCSIZE_PARAMS)).rgrc[0];
        let mut monitor: MONITORINFO = std::mem::zeroed();
        monitor.cbSize = std::mem::size_of_val(&monitor) as u32;
        if GetMonitorInfoW(
            MonitorFromRect(bounds, MONITOR_DEFAULTTONEAREST),
            &mut monitor,
        ) != 0
        {
            *bounds = monitor.rcWork;
            return 0;
        }
    }
    if message == WM_NCHITTEST {
        let mut point = POINT {
            x: l as i16 as i32,
            y: (l >> 16) as i16 as i32,
        };
        ScreenToClient(window, &mut point);
        if max_button.is_some_and(|r| {
            point.x >= (r.x as f32 * scale).round() as i32
                && point.y >= (r.y as f32 * scale).round() as i32
                && point.x < ((r.x + r.width) as f32 * scale).round() as i32
                && point.y < ((r.y + r.height) as f32 * scale).round() as i32
        }) {
            return HTMAXBUTTON as isize;
        }
    }
    if matches!(message, WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK) && w == HTMAXBUTTON as usize {
        return 0;
    }
    if (message == WM_NCLBUTTONUP && w == HTMAXBUTTON as usize)
        || (message == WM_NCLBUTTONDBLCLK && w == HTCAPTION as usize)
    {
        PostMessageW(
            window,
            WM_SYSCOMMAND,
            if IsZoomed(window) != 0 {
                SC_RESTORE
            } else {
                SC_MAXIMIZE
            } as usize,
            0,
        );
        return 0;
    }
    let result = CallWindowProcW(original, window, message, w, l);
    if message == WM_DPICHANGED {
        crate::runtime::chrome_changed();
    }
    if message == WM_NCDESTROY {
        FRAME.with(|f| *f.borrow_mut() = Frame::default());
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    fn rect(x: i32, y: i32, width: i32, height: i32) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }
    #[test]
    fn holes_keep_their_origin_when_crossing_card_edges() {
        let r = Region::new(
            &rect(100, 20, 200, 100),
            12,
            &[(rect(80, 10, 60, 50), 8), (rect(500, 0, 50, 50), 0)],
            1.5,
        );
        assert_eq!(r.card, [0, 0, 300, 150, 18]);
        assert_eq!(r.holes, [[-30, -15, 60, 60, 12]]);
    }
    #[test]
    fn radius_is_clamped_and_empty_holes_restore_card() {
        let r = Region::new(&rect(0, 0, 40, 10), 100, &[], 2.0);
        assert_eq!(r.card, [0, 0, 80, 20, 10]);
        assert!(r.holes.is_empty());
    }
    #[test]
    fn odd_gaps_preserve_outer_edges() {
        let p = gap_rects(
            &rect(10, 20, 200, 100),
            vec![rect(10, 20, 100, 100), rect(110, 20, 100, 100)],
            9,
        );
        assert_eq!((p[0].x, p[0].width, p[1].x, p[1].width), (10, 96, 115, 95));
        assert_eq!(p[1].x - p[0].x - p[0].width, 9);
    }
    #[test]
    fn grid_gaps_and_single_card() {
        let bounds = rect(0, 0, 200, 100);
        let p = gap_rects(
            &bounds,
            vec![rect(0, 0, 100, 50), rect(100, 50, 100, 50)],
            8,
        );
        assert_eq!((p[0].width, p[0].height, p[1].x, p[1].y), (96, 46, 104, 54));
        assert_eq!(gap_rects(&bounds, vec![bounds.clone()], 8)[0].width, 200);
    }
    #[test]
    fn native_region_subtraction_preserves_page_around_hole() {
        unsafe {
            let window = CreateWindowExW(
                0,
                windows_sys::w!("STATIC"),
                std::ptr::null(),
                WS_POPUP,
                0,
                0,
                200,
                100,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            );
            assert!(!window.is_null());
            let r = Region::new(
                &rect(0, 0, 200, 100),
                12,
                &[(rect(50, 20, 100, 60), 10)],
                1.0,
            );
            assert!(r.apply(window));
            let region = CreateRectRgn(0, 0, 0, 0);
            assert_ne!(GetWindowRgn(window, region), ERROR);
            assert_eq!(PtInRegion(region, 0, 0), 0);
            assert_eq!(PtInRegion(region, 100, 50), 0);
            assert_ne!(PtInRegion(region, 20, 50), 0);
            assert!(Region::new(&rect(0, 0, 200, 100), 12, &[], 1.0).apply(window));
            GetWindowRgn(window, region);
            assert_ne!(PtInRegion(region, 100, 50), 0);
            DeleteObject(region);
            DestroyWindow(window);
        }
    }
}
