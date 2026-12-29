#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(not(windows))]
fn main() {
    eprintln!("Nodecheck GUI поддерживается в Windows.");
}

#[cfg(windows)]
fn main() {
    native::launch();
}

#[cfg(windows)]
mod native {
    use std::{
        cell::RefCell,
        ffi::OsString,
        fs, io,
        os::windows::ffi::OsStringExt,
        path::{Path, PathBuf},
        ptr::{null, null_mut},
        sync::mpsc::{self, Receiver, TryRecvError},
        thread,
    };

    use windows_sys::Win32::{
        Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
        Graphics::Gdi::{GetStockObject, COLOR_BTNFACE, DEFAULT_GUI_FONT},
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Controls::Dialogs::{
                CommDlgExtendedError, GetOpenFileNameW, GetSaveFileNameW, OFN_EXPLORER,
                OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT, OFN_PATHMUSTEXIST,
                OPENFILENAMEW,
            },
            Input::KeyboardAndMouse::{EnableWindow, SetFocus},
            WindowsAndMessaging::*,
        },
    };

    const OPEN: u16 = 101;
    const SAVE: u16 = 102;
    const CHECK: u16 = 103;
    const TIMER: usize = 1;
    const CONFIG_LIMIT: usize = 256 * 1024;
    const EM_SETLIMITTEXT: u32 = 0x00c5;
    const SS_PATHELLIPSIS: u32 = 0x0000_8000;
    const EXAMPLE: &str = "# Имя;хост;порт[;тайм-аут_мс]\r\n# NAS;nas.example.invalid;445;1500\r\n";

    type Report = Result<(String, bool), String>;

    struct App {
        open: HWND,
        save: HWND,
        check: HWND,
        hint: HWND,
        config: HWND,
        result_label: HWND,
        result: HWND,
        status: HWND,
        path: Option<PathBuf>,
        clean: String,
        pending: Option<Receiver<Report>>,
    }

    thread_local! {
        static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }
    fn editor_text(s: &str) -> String {
        s.replace("\r\n", "\n").replace('\n', "\r\n")
    }

    unsafe fn set(hwnd: HWND, text: &str) {
        let w = wide(text);
        SetWindowTextW(hwnd, w.as_ptr());
    }
    unsafe fn get(hwnd: HWND) -> String {
        let len = GetWindowTextLengthW(hwnd);
        let mut buf = vec![0; len as usize + 1];
        let read = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
        String::from_utf16_lossy(&buf[..read as usize]).replace("\r\n", "\n")
    }
    unsafe fn alert(hwnd: HWND, text: &str) {
        MessageBoxW(
            hwnd,
            wide(text).as_ptr(),
            wide("Nodecheck").as_ptr(),
            MB_OK | MB_ICONWARNING,
        );
    }

    unsafe fn child(
        parent: HWND,
        class: &str,
        title: &str,
        style: u32,
        ex: u32,
        id: u16,
    ) -> io::Result<HWND> {
        let h = CreateWindowExW(
            ex,
            wide(class).as_ptr(),
            wide(title).as_ptr(),
            WS_CHILD | WS_VISIBLE | style,
            0,
            0,
            100,
            25,
            parent,
            id as usize as _,
            GetModuleHandleW(null()),
            null(),
        );
        if h.is_null() {
            return Err(io::Error::last_os_error());
        }
        let font = GetStockObject(DEFAULT_GUI_FONT);
        SendMessageW(h, WM_SETFONT, font as WPARAM, 1);
        Ok(h)
    }

    impl App {
        unsafe fn create(hwnd: HWND) -> io::Result<Self> {
            let open = child(hwnd, "BUTTON", "Открыть…", WS_TABSTOP, 0, OPEN)?;
            let save = child(hwnd, "BUTTON", "Сохранить", WS_TABSTOP, 0, SAVE)?;
            let check = child(hwnd, "BUTTON", "Проверить", WS_TABSTOP, 0, CHECK)?;
            let hint = child(hwnd, "STATIC", "Узлы: имя;хост;порт[;тайм-аут_мс]", 0, 0, 0)?;
            let edit = WS_TABSTOP | WS_VSCROLL | ES_MULTILINE as u32 | ES_AUTOVSCROLL as u32;
            let config = child(
                hwnd,
                "EDIT",
                EXAMPLE,
                edit | ES_WANTRETURN as u32,
                WS_EX_CLIENTEDGE,
                0,
            )?;
            SendMessageW(config, EM_SETLIMITTEXT, CONFIG_LIMIT, 0);
            let result_label = child(hwnd, "STATIC", "Результаты TCP-проверки", 0, 0, 0)?;
            let result = child(
                hwnd,
                "EDIT",
                "Нажми «Проверить», чтобы запустить проверку.",
                edit | ES_READONLY as u32,
                WS_EX_CLIENTEDGE,
                0,
            )?;
            let status = child(hwnd, "STATIC", "", SS_PATHELLIPSIS, 0, 0)?;
            let mut app = Self {
                open,
                save,
                check,
                hint,
                config,
                result_label,
                result,
                status,
                path: None,
                clean: get(config),
                pending: None,
            };
            let next_to_exe = std::env::current_exe()
                .ok()
                .map(|p| p.with_file_name("nodes.txt"));
            if let Some(path) = next_to_exe.filter(|p| p.is_file()) {
                app.load(hwnd, path);
            } else {
                set(
                    app.status,
                    "Новый список. Можно открыть существующий nodes.txt.",
                );
            }
            Ok(app)
        }

        unsafe fn layout(&self, hwnd: HWND) {
            let mut bounds = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            if GetClientRect(hwnd, &mut bounds) == 0 {
                return;
            }
            let w = (bounds.right - 28).max(0);
            let h = bounds.bottom;
            let cfg_h = ((h - 143) * 44 / 100).max(0);
            let out_y = 103 + cfg_h;
            for (control, x, y, width, height) in [
                (self.open, 14, 14, 113, 30),
                (self.save, 135, 14, 113, 30),
                (self.check, 256, 14, 128, 30),
                (self.hint, 14, 54, w, 20),
                (self.config, 14, 77, w, cfg_h),
                (self.result_label, 14, 83 + cfg_h, w, 19),
                (self.result, 14, out_y, w, (h - out_y - 36).max(0)),
                (self.status, 14, (h - 25).max(0), w, 19),
            ] {
                MoveWindow(control, x, y, width, height, 1);
            }
        }

        unsafe fn discard_ok(&self, hwnd: HWND) -> bool {
            get(self.config) == self.clean
                || MessageBoxW(
                    hwnd,
                    wide("Есть несохранённые изменения. Продолжить без сохранения?").as_ptr(),
                    wide("Nodecheck").as_ptr(),
                    MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
                ) == IDYES
        }

        unsafe fn load(&mut self, hwnd: HWND, path: PathBuf) {
            fn read(path: &Path) -> io::Result<String> {
                if fs::metadata(path)?.len() > CONFIG_LIMIT as u64 {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "файл больше 256 КиБ",
                    ));
                }
                let s = fs::read_to_string(path)?;
                let s = s.trim_start_matches('\u{feff}');
                if s.contains('\0') || editor_text(s).encode_utf16().count() > CONFIG_LIMIT {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "текст не помещается в редактор",
                    ));
                }
                Ok(s.into())
            }
            match read(&path) {
                Ok(data) => {
                    set(self.config, &editor_text(&data));
                    self.clean = get(self.config);
                    set(self.status, &format!("Открыт: {}", path.display()));
                    self.path = Some(path);
                    set(self.result, "Нажми «Проверить», чтобы запустить проверку.");
                }
                Err(e) => {
                    set(
                        self.status,
                        &format!("Не удалось открыть: {}", path.display()),
                    );
                    alert(
                        hwnd,
                        &format!(
                            "Не удалось открыть {}\n{e}\nФайл должен быть в UTF-8.",
                            path.display()
                        ),
                    );
                }
            }
        }

        unsafe fn save(&mut self, hwnd: HWND) {
            let path = match self.path.clone() {
                Some(path) => path,
                None => match dialog(hwnd, true) {
                    Ok(Some(path)) => path,
                    Ok(None) => return,
                    Err(error) => {
                        alert(hwnd, &error);
                        return;
                    }
                },
            };
            let text = get(self.config);
            match fs::write(&path, editor_text(&text)) {
                Ok(()) => {
                    set(self.status, &format!("Сохранён: {}", path.display()));
                    self.clean = text;
                    self.path = Some(path);
                }
                Err(e) => alert(
                    hwnd,
                    &format!("Не удалось сохранить {}\n{e}", path.display()),
                ),
            }
        }

        unsafe fn start(&mut self, hwnd: HWND) {
            if self.pending.is_some() {
                return;
            }
            let text = get(self.config);
            if SetTimer(hwnd, TIMER, 100, None) == 0 {
                alert(hwnd, "Не удалось запустить таймер проверки.");
                return;
            }
            let (send, receive) = mpsc::channel();
            let spawn = thread::Builder::new()
                .name("nodecheck-worker".into())
                .spawn(move || {
                    let _ = send.send(nodecheck::report(&text));
                });
            if let Err(e) = spawn {
                KillTimer(hwnd, TIMER);
                alert(hwnd, &format!("Не удалось запустить проверку: {e}"));
                return;
            }
            self.pending = Some(receive);
            set(self.result, "Проверяю узлы…");
            set(
                self.status,
                "Идёт проверка. Для недоступных узлов понадобится время.",
            );
            for control in [self.check, self.open, self.save, self.config] {
                EnableWindow(control, 0);
            }
        }

        unsafe fn tick(&mut self, hwnd: HWND) {
            let Some(rx) = &self.pending else {
                return;
            };
            let report = match rx.try_recv() {
                Ok(report) => report,
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => Err("Проверка прервалась.".into()),
            };
            self.pending = None;
            KillTimer(hwnd, TIMER);
            for control in [self.check, self.open, self.save, self.config] {
                EnableWindow(control, 1);
            }
            match report {
                Ok((report, all_ok)) => {
                    set(self.result, &editor_text(&report));
                    set(
                        self.status,
                        if all_ok {
                            "Все узлы доступны по TCP."
                        } else {
                            "Проверка завершена. Есть узлы с ошибками."
                        },
                    );
                }
                Err(error) => {
                    set(self.result, &format!("Ошибка конфига: {error}"));
                    set(self.status, "Исправь конфиг и запусти проверку снова.");
                }
            }
        }
    }

    unsafe fn dialog(hwnd: HWND, save: bool) -> Result<Option<PathBuf>, String> {
        let mut buf = vec![0u16; 32_768];
        if save {
            let title = wide("nodes.txt");
            buf[..title.len()].copy_from_slice(&title);
        }
        let filter = wide("Текстовые файлы (*.txt)\0*.txt\0Все файлы (*.*)\0*.*\0");
        let suffix = wide("txt");
        let title = wide(if save {
            "Сохранить список узлов"
        } else {
            "Открыть список узлов"
        });
        let mut ofn: OPENFILENAMEW = std::mem::zeroed();
        ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
        ofn.hwndOwner = hwnd;
        ofn.lpstrFilter = filter.as_ptr();
        ofn.nFilterIndex = 1;
        ofn.lpstrFile = buf.as_mut_ptr();
        ofn.nMaxFile = buf.len() as u32;
        ofn.lpstrTitle = title.as_ptr();
        ofn.lpstrDefExt = suffix.as_ptr();
        ofn.Flags = OFN_EXPLORER
            | OFN_PATHMUSTEXIST
            | OFN_NOCHANGEDIR
            | if save {
                OFN_OVERWRITEPROMPT
            } else {
                OFN_FILEMUSTEXIST
            };
        let success = if save {
            GetSaveFileNameW(&mut ofn)
        } else {
            GetOpenFileNameW(&mut ofn)
        };
        if success != 0 {
            let len = buf.iter().position(|&n| n == 0).unwrap_or(buf.len());
            return Ok(Some(OsString::from_wide(&buf[..len]).into()));
        }
        match CommDlgExtendedError() {
            0 => Ok(None),
            n => Err(format!(
                "Не удалось открыть диалог выбора файла (0x{n:04X})."
            )),
        }
    }

    unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        match msg {
            WM_GETMINMAXINFO if lp != 0 => {
                let min = &mut *(lp as *mut MINMAXINFO);
                min.ptMinTrackSize.x = 520;
                min.ptMinTrackSize.y = 420;
                0
            }
            WM_SIZE | WM_TIMER | WM_COMMAND | WM_CLOSE => {
                let handled = APP.with(|cell| {
                    let Ok(mut state) = cell.try_borrow_mut() else {
                        return false;
                    };
                    let Some(app) = state.as_mut() else {
                        return false;
                    };
                    match msg {
                        WM_SIZE => app.layout(hwnd),
                        WM_TIMER if wp == TIMER => app.tick(hwnd),
                        WM_COMMAND if (wp >> 16) & 0xffff == 0 => match wp as u16 {
                            OPEN => {
                                if app.discard_ok(hwnd) {
                                    match dialog(hwnd, false) {
                                        Ok(Some(path)) => app.load(hwnd, path),
                                        Ok(None) => {}
                                        Err(error) => alert(hwnd, &error),
                                    }
                                }
                            }
                            SAVE => app.save(hwnd),
                            CHECK => app.start(hwnd),
                            _ => return false,
                        },
                        WM_CLOSE => {
                            if !app.discard_ok(hwnd) {
                                return true;
                            }
                            return false;
                        }
                        _ => return false,
                    }
                    true
                });
                if handled {
                    0
                } else {
                    DefWindowProcW(hwnd, msg, wp, lp)
                }
            }
            WM_DESTROY => {
                KillTimer(hwnd, TIMER);
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }

    pub fn launch() {
        // All HWNDs and application state remain on this UI thread. The worker
        // receives only owned UTF-8 text and sends a report through a channel.
        let result = unsafe { run() };
        if let Err(e) = result {
            unsafe {
                alert(null_mut(), &format!("Не удалось запустить Nodecheck: {e}"));
            }
        }
    }

    unsafe fn run() -> io::Result<()> {
        let instance = GetModuleHandleW(null());
        let class = wide("NodecheckWindowV2");
        let mut wc: WNDCLASSW = std::mem::zeroed();
        wc.hInstance = instance;
        wc.lpszClassName = class.as_ptr();
        wc.lpfnWndProc = Some(wnd_proc);
        wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
        wc.hIcon = LoadIconW(null_mut(), IDI_APPLICATION);
        wc.hbrBackground = (COLOR_BTNFACE as usize + 1) as _;
        if RegisterClassW(&wc) == 0 {
            return Err(io::Error::last_os_error());
        }
        let hwnd = CreateWindowExW(
            0,
            class.as_ptr(),
            wide("Nodecheck 0.2 | Проверка узлов").as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            850,
            620,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if hwnd.is_null() {
            return Err(io::Error::last_os_error());
        }
        let app = App::create(hwnd)?;
        app.layout(hwnd);
        let input = app.config;
        APP.with(|state| *state.borrow_mut() = Some(app));
        ShowWindow(hwnd, SW_SHOW);
        SetFocus(input);
        let mut msg: MSG = std::mem::zeroed();
        loop {
            match GetMessageW(&mut msg, null_mut(), 0, 0) {
                -1 => return Err(io::Error::last_os_error()),
                0 => return Ok(()),
                _ => {
                    if IsDialogMessageW(hwnd, &msg) == 0 {
                        TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }
            }
        }
    }
}
