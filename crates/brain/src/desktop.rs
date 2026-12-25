//! What of Bombers itself is on the Windows desktop: the icon by the clock, and a word
//! when there is no window to say it in.
#![allow(unsafe_code)]

use std::ptr::null_mut;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

use anyhow::Result;
use shared::parts::Notice;
use tokio::sync::mpsc::UnboundedSender;
use tray_icon::menu::{Menu, MenuEvent, MenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows_sys::Win32::UI::Shell::{
    NIF_INFO, NIIF_NOSOUND, NIM_MODIFY, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, DispatchMessageW, GetForegroundWindow, GetMessageW, GetSystemMetrics,
    GetWindowThreadProcessId, MB_ICONWARNING, MB_OK, MB_SETFOREGROUND, MSG, MessageBoxW,
    PM_NOREMOVE, PeekMessageW, PostThreadMessageW, SM_CXSMICON, SM_CYSMICON, TranslateMessage,
    WM_APP,
};

use crate::asker::Asker;
use crate::play_key::{PlayKey, Playing};
use crate::room::News;

const OPEN: &str = "open";
const QUIT: &str = "quit";
/// The one `build.rs` puts in the program.
const BOMB: u16 = 1;
/// More than the user can turn the icon off and on again.
const ICONS: u32 = 1000;

enum Order {
    Icon(bool),
    Playing(Option<Playing>),
    Notice(String),
    Ring(Notice),
    End,
}

/// Where the brain tells the desktop's thread what to do.
pub struct Desktop {
    thread: u32,
    orders: Sender<Order>,
}

impl Desktop {
    pub fn icon(&self, is_shown: bool) {
        self.order(Order::Icon(is_shown));
    }

    pub fn playing(&self, playing: Option<Playing>) {
        self.order(Order::Playing(playing));
    }

    pub fn notice(&self, words: String) {
        self.order(Order::Notice(words));
    }

    pub fn ring(&self, notice: Notice) {
        self.order(Order::Ring(notice));
    }

    pub fn end(&self) {
        self.order(Order::End);
    }

    fn order(&self, order: Order) {
        let _ = self.orders.send(order);
        // SAFETY: it only wakes the thread, which looks at the orders itself.
        unsafe { PostThreadMessageW(self.thread, WM_APP, 0, 0) };
    }
}

/// Belongs to the thread that made it, and stays there.
pub struct Here {
    orders: Receiver<Order>,
    icon: Option<TrayIcon>,
    news: UnboundedSender<News>,
    /// Made the first time something plays.
    key: Option<PlayKey>,
    playing: Option<Playing>,
}

pub fn desktop(news: UnboundedSender<News>) -> (Desktop, Here) {
    let (say, orders) = channel();
    // SAFETY: both only tell Windows about this program and this thread. A thread hears
    // nothing before it has looked for a message once.
    let thread = unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let mut message = MSG::default();
        PeekMessageW(&mut message, null_mut(), 0, 0, PM_NOREMOVE);
        GetCurrentThreadId()
    };
    let (menu, here) = (news.clone(), news.clone());
    MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
        let news = match event.id.as_ref() {
            OPEN => News::Open,
            _ => News::Quit,
        };
        let_others_in_front();
        let _ = menu.send(news);
    })));
    TrayIconEvent::set_event_handler(Some(move |event| {
        if let TrayIconEvent::Click {
            button: MouseButton::Left,
            button_state: MouseButtonState::Up,
            ..
        } = event
        {
            let_others_in_front();
            let _ = news.send(News::Open);
        }
    }));
    let desktop = Desktop {
        thread,
        orders: say,
    };
    let here = Here {
        orders,
        icon: None,
        news: here,
        key: None,
        playing: None,
    };
    (desktop, here)
}

impl Here {
    /// Until it is told to end.
    pub fn stay(mut self) {
        loop {
            // An open menu can swallow a wake, so they are looked at after every message.
            while let Ok(order) = self.orders.try_recv() {
                match order {
                    Order::Icon(false) => self.icon = None,
                    // Without it Bombers still runs, and opening it again brings the window.
                    Order::Icon(true) if self.icon.is_none() => self.icon = icon().ok(),
                    Order::Icon(true) => {}
                    Order::Playing(playing) => self.play(playing),
                    Order::Notice(words) => notice(&words),
                    Order::Ring(rang) => self.ring(&rang),
                    Order::End => return,
                }
            }
            let mut message = MSG::default();
            // SAFETY: the usual loop of a Windows thread, with a message of its own.
            unsafe {
                if GetMessageW(&mut message, null_mut(), 0, 0) <= 0 {
                    return;
                }
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    }
}

impl Here {
    // The window shows it itself while the user is in it.
    fn ring(&self, rang: &Notice) {
        if is_in_bombers() {
            return;
        }
        let is_shown = self.icon.as_ref().is_some_and(|icon| show(icon, rang));
        if !is_shown {
            notice(&rang.text);
        }
    }

    // Without the key everything still plays, and the window has buttons for it.
    fn play(&mut self, playing: Option<Playing>) {
        if playing == self.playing {
            return;
        }
        if self.key.is_none() {
            let news = self.news.clone();
            self.key = PlayKey::new(move |press| drop(news.send(News::Press(press)))).ok();
        }
        if let Some(key) = &self.key {
            let _ = key.show(playing.as_ref());
        }
        self.playing = playing;
    }
}

fn is_in_bombers() -> bool {
    let mut process = 0;
    // SAFETY: it only asks which program the window in front is from.
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut process) };
    Asker::of(process) == Some(Asker::Window)
}

/// As a notification of Windows, by the icon. Windows keeps it back while the user doesn't want
/// any. It makes no sound, since Bombers has its own.
fn show(icon: &TrayIcon, rang: &Notice) -> bool {
    let mut data = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: icon.window_handle(),
        uFlags: NIF_INFO,
        dwInfoFlags: NIIF_NOSOUND,
        ..Default::default()
    };
    fill(&mut data.szInfo, &rang.text);
    fill(&mut data.szInfoTitle, "Bombers");
    // The icon's number is its maker's own, and counts up. Its window has only the one.
    (0..ICONS).any(|number| {
        data.uID = number;
        // SAFETY: all of it is of the size it says, and Windows copies it.
        unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) != 0 }
    })
}

fn fill(to: &mut [u16], words: &str) {
    // The last stays zero, which is where Windows stops.
    let room = to.len() - 1;
    let mut units = [0; 2];
    let mut at = 0;
    for letter in words.chars() {
        let letter = letter.encode_utf16(&mut units);
        if at + letter.len() > room {
            return;
        }
        to[at..at + letter.len()].copy_from_slice(letter);
        at += letter.len();
    }
}

fn icon() -> Result<TrayIcon> {
    let menu = Menu::with_items(&[
        &MenuItem::with_id(OPEN, "Open Bombers", true, None),
        &MenuItem::with_id(QUIT, "Quit Bombers", true, None),
    ])?;
    // SAFETY: it only asks for two numbers.
    let size = unsafe { (GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON)) };
    let size = (size.0.cast_unsigned(), size.1.cast_unsigned());
    let icon = TrayIconBuilder::new()
        .with_tooltip("Bombers")
        .with_icon(Icon::from_resource(BOMB, Some(size))?)
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false);
    Ok(icon.build()?)
}

/// Windows lets a window come to the front only when the program the user just touched says so.
pub fn let_others_in_front() {
    const ANYONE: u32 = u32::MAX;
    // SAFETY: it only gives a permission away, or does nothing.
    unsafe { AllowSetForegroundWindow(ANYONE) };
}

pub fn notice(words: &str) {
    let wide = |words: &str| words.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (words, title) = (wide(words), wide("Bombers"));
    let how = MB_OK | MB_ICONWARNING | MB_SETFOREGROUND;
    // SAFETY: both end in a zero, and live until it is closed.
    unsafe { MessageBoxW(null_mut(), words.as_ptr(), title.as_ptr(), how) };
}
