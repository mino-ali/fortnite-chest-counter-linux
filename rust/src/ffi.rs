use gtk::glib::ObjectType;
use gtk::prelude::*;
use std::ffi::CString;
use std::os::raw::{c_char, c_int, c_void};

pub const LAYER_OVERLAY: c_int = 3;
pub const KEYBOARD_MODE_NONE: c_int = 0;
pub const EDGE_LEFT: c_int = 0;
pub const EDGE_TOP: c_int = 2;
pub const INDICATOR_CATEGORY_APP_STATUS: c_int = 0;
pub const INDICATOR_STATUS_ACTIVE: c_int = 1;

#[allow(non_camel_case_types)]
pub type GtkWindowPtr = *mut c_void;
#[allow(non_camel_case_types)]
pub type GtkMenuPtr = *mut c_void;
#[allow(non_camel_case_types)]
pub type AppIndicatorPtr = *mut c_void;

extern "C" {
    fn gtk_layer_init_for_window(window: GtkWindowPtr);
    fn gtk_layer_set_layer(window: GtkWindowPtr, layer: c_int);
    fn gtk_layer_set_keyboard_mode(window: GtkWindowPtr, mode: c_int);
    fn gtk_layer_set_exclusive_zone(window: GtkWindowPtr, exclusive_zone: c_int);
    fn gtk_layer_set_anchor(window: GtkWindowPtr, edge: c_int, anchor_to_edge: c_int);
    fn gtk_layer_set_margin(window: GtkWindowPtr, edge: c_int, margin_size: c_int);

    fn app_indicator_new(
        id: *const c_char,
        icon_name: *const c_char,
        category: c_int,
    ) -> AppIndicatorPtr;
    fn app_indicator_set_status(self_: AppIndicatorPtr, status: c_int);
    fn app_indicator_set_menu(self_: AppIndicatorPtr, menu: GtkMenuPtr);
}

pub fn init_overlay_window(win: &gtk::Window) {
    let ptr: GtkWindowPtr = win.as_ptr() as GtkWindowPtr;
    unsafe {
        gtk_layer_init_for_window(ptr);
        gtk_layer_set_layer(ptr, LAYER_OVERLAY);
        gtk_layer_set_keyboard_mode(ptr, KEYBOARD_MODE_NONE);
        gtk_layer_set_exclusive_zone(ptr, -1);
        gtk_layer_set_anchor(ptr, EDGE_TOP, 1);
        gtk_layer_set_anchor(ptr, EDGE_LEFT, 1);
    }
}

pub fn set_overlay_margins(win: &gtk::Window, left: i32, top: i32) {
    let ptr: GtkWindowPtr = win.as_ptr() as GtkWindowPtr;
    unsafe {
        gtk_layer_set_margin(ptr, EDGE_LEFT, left);
        gtk_layer_set_margin(ptr, EDGE_TOP, top);
    }
}

pub struct TrayIndicator {
    ptr: AppIndicatorPtr,
}

impl TrayIndicator {
    pub fn new(id: &str, icon_path: &str, menu: &gtk::Menu) -> Self {
        let c_id = CString::new(id).unwrap();
        let c_icon = CString::new(icon_path).unwrap();
        let menu_ptr: GtkMenuPtr = menu.upcast_ref::<gtk::Widget>().as_ptr() as GtkMenuPtr;
        unsafe {
            let ptr = app_indicator_new(c_id.as_ptr(), c_icon.as_ptr(), INDICATOR_CATEGORY_APP_STATUS);
            app_indicator_set_status(ptr, INDICATOR_STATUS_ACTIVE);
            app_indicator_set_menu(ptr, menu_ptr);
            Self { ptr }
        }
    }
}

impl Drop for TrayIndicator {
    fn drop(&mut self) {
        let _ = self.ptr;
    }
}
