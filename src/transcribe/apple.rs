use super::engine::{SpeechEngine, TranscriptionEvent};
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc;

/// Apple Speech Framework integration via Objective-C FFI
///
/// Uses SFSpeechRecognizer + SFSpeechAudioBufferRecognitionRequest
/// for on-device speech recognition (macOS 10.15+).
///
/// On ARM64 macOS, objc_msgSend is NOT variadic — it uses a fixed calling
/// convention. We must cast it to typed function pointers for each call site.
///
/// Apple Speech callbacks are delivered via the RunLoop. We spin a dedicated
/// thread running CFRunLoopRun so callbacks actually fire.

#[cfg(target_os = "macos")]
mod ffi {
    use std::ffi::c_void;
    use std::ptr;

    type Id = *mut c_void;
    type Sel = *mut c_void;

    #[link(name = "objc", kind = "dylib")]
    extern "C" {
        fn objc_getClass(name: *const i8) -> Id;
        fn sel_registerName(name: *const i8) -> Sel;
        fn objc_msgSend(); // raw symbol — cast to typed fn pointers
    }

    // CoreFoundation RunLoop
    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFRunLoopRun();
        fn CFRunLoopRunInMode(mode: *mut c_void, seconds: f64, returnAfterSourceHandled: u8) -> i32;
    }

    extern "C" {
        static kCFRunLoopDefaultMode: *mut c_void;
    }

    fn cls(name: &str) -> Id {
        let name = std::ffi::CString::new(name).unwrap();
        unsafe { objc_getClass(name.as_ptr()) }
    }

    fn sel(name: &str) -> Sel {
        let name = std::ffi::CString::new(name).unwrap();
        unsafe { sel_registerName(name.as_ptr()) }
    }

    // Typed objc_msgSend trampolines

    unsafe fn send0(obj: Id, sel: Sel) -> Id {
        let f: unsafe extern "C" fn(Id, Sel) -> Id =
            std::mem::transmute(objc_msgSend as *const ());
        f(obj, sel)
    }

    unsafe fn send1<A>(obj: Id, sel: Sel, a: A) -> Id {
        let f: unsafe extern "C" fn(Id, Sel, A) -> Id =
            std::mem::transmute(objc_msgSend as *const ());
        f(obj, sel, a)
    }

    unsafe fn send2<A, B>(obj: Id, sel: Sel, a: A, b: B) -> Id {
        let f: unsafe extern "C" fn(Id, Sel, A, B) -> Id =
            std::mem::transmute(objc_msgSend as *const ());
        f(obj, sel, a, b)
    }

    unsafe fn alloc(class_name: &str) -> Id {
        send0(cls(class_name), sel("alloc"))
    }

    unsafe fn create_nsstring(s: &str) -> Id {
        let f: unsafe extern "C" fn(Id, Sel, *const u8, usize, usize) -> Id =
            std::mem::transmute(objc_msgSend as *const ());
        f(
            alloc("NSString"),
            sel("initWithBytes:length:encoding:"),
            s.as_ptr(),
            s.len(),
            4, // NSUTF8StringEncoding
        )
    }

    unsafe fn nsstring_to_string(nsstr: Id) -> String {
        if nsstr.is_null() {
            return String::new();
        }
        let utf8: *const i8 = send0(nsstr, sel("UTF8String")) as *const i8;
        if utf8.is_null() {
            return String::new();
        }
        std::ffi::CStr::from_ptr(utf8)
            .to_string_lossy()
            .into_owned()
    }

    // -----------------------------------------------------------------------

    /// Holds the ObjC objects. All operations must happen on the RunLoop thread.
    pub struct AppleSpeechInner {
        recognizer: Id,
        request: Id,
        _task: Id,
        is_running: bool,
    }

    unsafe impl Send for AppleSpeechInner {}
    unsafe impl Sync for AppleSpeechInner {}

    impl AppleSpeechInner {
        pub fn new(
            _tx: tokio::sync::mpsc::UnboundedSender<super::TranscriptionEvent>,
            locale: &str,
        ) -> Result<Self, String> {
            unsafe {
                let locale_str = create_nsstring(locale);
                let ns_locale = send1(
                    alloc("NSLocale"),
                    sel("initWithLocaleIdentifier:"),
                    locale_str,
                );

                let recognizer = send1(
                    alloc("SFSpeechRecognizer"),
                    sel("initWithLocale:"),
                    ns_locale,
                );
                if recognizer.is_null() {
                    return Err("Failed to create SFSpeechRecognizer. \
                        Speech recognition may not be available."
                        .into());
                }

                // [recognizer isAvailable]
                let available = send0(recognizer, sel("isAvailable")) as usize;
                if available == 0 {
                    return Err(
                        "Speech recognition is not available on this device.".into(),
                    );
                }

                // SFSpeechAudioBufferRecognitionRequest
                let request = send0(
                    alloc("SFSpeechAudioBufferRecognitionRequest"),
                    sel("init"),
                );
                if request.is_null() {
                    return Err("Failed to create recognition request.".into());
                }

                // [request setShouldReportPartialResults:YES]
                send1(request, sel("setShouldReportPartialResults:"), 1i8);

                // [request setRequiresOnDeviceRecognition:YES] (macOS 13+)
                send1(request, sel("setRequiresOnDeviceRecognition:"), 1i8);

                Ok(Self {
                    recognizer,
                    request,
                    _task: ptr::null_mut(),
                    is_running: false,
                })
            }
        }

        pub fn start(
            &mut self,
            tx: tokio::sync::mpsc::UnboundedSender<super::TranscriptionEvent>,
        ) -> Result<(), String> {
            unsafe {
                let tx_clone = tx.clone();

                #[allow(deprecated)]
                let block = block2::ConcreteBlock::new(
                    move |result: *mut c_void, error: *mut c_void| {
                        if !error.is_null() {
                            let desc = send0(error, sel("localizedDescription"));
                            let err_str = nsstring_to_string(desc);
                            let _ =
                                tx_clone.send(super::TranscriptionEvent::Error(err_str));
                            return;
                        }
                        if !result.is_null() {
                            let transcription =
                                send0(result, sel("bestTranscription"));
                            if !transcription.is_null() {
                                let formatted =
                                    send0(transcription, sel("formattedString"));
                                let text = nsstring_to_string(formatted);
                                let is_final =
                                    send0(result, sel("isFinal")) as usize != 0;
                                if is_final {
                                    let _ = tx_clone
                                        .send(super::TranscriptionEvent::Final(text));
                                } else {
                                    let _ = tx_clone
                                        .send(super::TranscriptionEvent::Partial(text));
                                }
                            }
                        }
                    },
                );
                let block = block.copy();

                self._task = send2(
                    self.recognizer,
                    sel("recognitionTaskWithRequest:resultHandler:"),
                    self.request,
                    &*block as *const _ as Id,
                );

                self.is_running = true;
                let _ = tx.send(super::TranscriptionEvent::Ready);
                Ok(())
            }
        }

        pub fn feed_audio(
            &self,
            samples: &[f32],
            sample_rate: f64,
        ) -> Result<(), String> {
            if !self.is_running {
                return Ok(());
            }
            unsafe {
                // AVAudioFormat(commonFormat:sampleRate:channels:interleaved:)
                let format: Id = {
                    let f: unsafe extern "C" fn(Id, Sel, usize, f64, u32, i8) -> Id =
                        std::mem::transmute(objc_msgSend as *const ());
                    f(
                        alloc("AVAudioFormat"),
                        sel("initWithCommonFormat:sampleRate:channels:interleaved:"),
                        1,           // AVAudioPCMFormatFloat32
                        sample_rate,
                        1,           // mono
                        0,           // not interleaved
                    )
                };
                if format.is_null() {
                    return Err("Failed to create AVAudioFormat".into());
                }

                let frame_count = samples.len() as u32;
                let buffer = send2(
                    alloc("AVAudioPCMBuffer"),
                    sel("initWithPCMFormat:frameCapacity:"),
                    format,
                    frame_count,
                );
                if buffer.is_null() {
                    return Err("Failed to create AVAudioPCMBuffer".into());
                }

                send1(buffer, sel("setFrameLength:"), frame_count);

                let channel_data: *mut *mut f32 =
                    send0(buffer, sel("floatChannelData")) as *mut *mut f32;
                if !channel_data.is_null() {
                    let data_ptr = *channel_data;
                    if !data_ptr.is_null() {
                        std::ptr::copy_nonoverlapping(
                            samples.as_ptr(),
                            data_ptr,
                            samples.len(),
                        );
                    }
                }

                send1(self.request, sel("appendAudioPCMBuffer:"), buffer);
                Ok(())
            }
        }

        pub fn finish(&self) -> Result<(), String> {
            unsafe {
                send0(self.request, sel("endAudio"));
            }
            Ok(())
        }
    }

    pub fn request_authorization(
        tx: tokio::sync::mpsc::UnboundedSender<super::TranscriptionEvent>,
    ) {
        unsafe {
            let speech_cls = cls("SFSpeechRecognizer");
            let tx_clone = tx.clone();

            #[allow(deprecated)]
            let block = block2::ConcreteBlock::new(move |status: isize| {
                match status {
                    0 => {
                        let _ = tx_clone.send(super::TranscriptionEvent::Error(
                            "Speech recognition authorization not determined.".into(),
                        ));
                    }
                    1 => {
                        let _ = tx_clone.send(super::TranscriptionEvent::Error(
                            "Speech recognition denied. Enable in System Settings \
                             > Privacy & Security > Speech Recognition."
                                .into(),
                        ));
                    }
                    2 => {
                        let _ = tx_clone.send(super::TranscriptionEvent::Error(
                            "Speech recognition is restricted on this device.".into(),
                        ));
                    }
                    3 => {
                        let _ = tx_clone.send(super::TranscriptionEvent::Ready);
                    }
                    _ => {}
                }
            });
            let block = block.copy();

            send1(
                speech_cls,
                sel("requestAuthorization:"),
                &*block as *const _ as Id,
            );
        }
    }

    /// Spin the CoreFoundation RunLoop so Apple Speech callbacks get delivered.
    /// Call from a dedicated thread. Returns when `stop` is called.
    pub fn run_runloop() {
        unsafe {
            CFRunLoopRun();
        }
    }

    /// Stop the RunLoop (call from any thread if you have the rl ref,
    /// but easiest to just let the thread end naturally).
    pub fn tick_runloop() {
        unsafe {
            // Process pending callbacks for up to 50ms
            CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.05, 0);
        }
    }
}

// ---------------------------------------------------------------------------

pub struct AppleSpeechEngine {
    #[cfg(target_os = "macos")]
    inner: Arc<Mutex<ffi::AppleSpeechInner>>,
    tx: mpsc::UnboundedSender<TranscriptionEvent>,
    sample_rate: f64,
    /// Handle for the RunLoop thread
    #[cfg(target_os = "macos")]
    _runloop_handle: Option<std::thread::JoinHandle<()>>,
}

impl AppleSpeechEngine {
    pub fn new(
        tx: mpsc::UnboundedSender<TranscriptionEvent>,
        locale: &str,
        sample_rate: u32,
    ) -> Result<Self, String> {
        #[cfg(target_os = "macos")]
        {
            let inner = ffi::AppleSpeechInner::new(tx.clone(), locale)?;

            // Spawn a thread to run the CoreFoundation RunLoop.
            // Apple Speech dispatches recognition results to the RunLoop,
            // so without this the callbacks never fire.
            let runloop_handle = std::thread::Builder::new()
                .name("tv-runloop".into())
                .spawn(|| {
                    ffi::run_runloop();
                })
                .map_err(|e| format!("Failed to start RunLoop thread: {}", e))?;

            Ok(Self {
                inner: Arc::new(Mutex::new(inner)),
                tx,
                sample_rate: sample_rate as f64,
                _runloop_handle: Some(runloop_handle),
            })
        }
        #[cfg(not(target_os = "macos"))]
        {
            Err("Apple Speech is only available on macOS.".into())
        }
    }

    pub fn start(&self) -> Result<(), String> {
        #[cfg(target_os = "macos")]
        {
            let mut inner = self.inner.lock().map_err(|e| e.to_string())?;
            inner.start(self.tx.clone())
        }
        #[cfg(not(target_os = "macos"))]
        {
            Err("Apple Speech is only available on macOS.".into())
        }
    }

    pub fn request_authorization(&self) {
        #[cfg(target_os = "macos")]
        {
            ffi::request_authorization(self.tx.clone());
        }
    }

    /// Tick the RunLoop to process pending callbacks.
    /// Must be called periodically from the main loop.
    #[cfg(target_os = "macos")]
    pub fn tick(&self) {
        ffi::tick_runloop();
    }
}

impl SpeechEngine for AppleSpeechEngine {
    fn feed_audio(&self, samples: &[f32]) -> Result<(), String> {
        #[cfg(target_os = "macos")]
        {
            let inner = self.inner.lock().map_err(|e| e.to_string())?;
            inner.feed_audio(samples, self.sample_rate)
        }
        #[cfg(not(target_os = "macos"))]
        {
            Ok(())
        }
    }

    fn finish(&self) -> Result<(), String> {
        #[cfg(target_os = "macos")]
        {
            let inner = self.inner.lock().map_err(|e| e.to_string())?;
            inner.finish()
        }
        #[cfg(not(target_os = "macos"))]
        {
            Ok(())
        }
    }

    fn name(&self) -> &str {
        "Apple Speech"
    }

    fn description(&self) -> &str {
        "macOS native speech recognition (local, no API key)"
    }
}
