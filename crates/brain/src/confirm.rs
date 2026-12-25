//! Windows asks whether it is the user, with its own PIN, their face or a finger.
#![allow(unsafe_code)]

use windows::Security::Credentials::UI::{
    UserConsentVerificationResult as Said, UserConsentVerifier,
};
use windows::Win32::System::WinRT::IUserConsentVerifierInterop;
use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
use windows::core::{HSTRING, Result, factory};
use windows_future::IAsyncOperation;

/// Waits for as long as the user takes.
pub fn it_is_the_user() -> std::result::Result<(), String> {
    let why = match ask() {
        Ok(Said::Verified) => return Ok(()),
        Ok(Said::DeviceNotPresent | Said::NotConfiguredForUser) => {
            "Windows has no PIN, face or finger of yours to ask for. Set one up in Windows' settings, under Accounts, and try again"
        }
        Ok(Said::DisabledByPolicy) => "Whoever manages this PC has turned that off in Windows",
        Ok(Said::RetriesExhausted) => "That was wrong too often. Try again later",
        Ok(Said::DeviceBusy) => "Windows is busy with that already. Try again",
        Ok(_) => "Windows didn't confirm that it is you, so nothing has changed",
        Err(why) => return Err(format!("Windows can't ask whether it is you: {why}")),
    };
    Err(why.into())
}

fn ask() -> Result<Said> {
    let asks = factory::<UserConsentVerifier, IUserConsentVerifierInterop>()?;
    let words = HSTRING::from("Bombers has to know that it is you, to make a new PIN");
    // SAFETY: it is only what the question is shown over. Without one Windows shows it by itself.
    let asked: IAsyncOperation<Said> =
        unsafe { asks.RequestVerificationForWindowAsync(GetForegroundWindow(), &words)? };
    asked.join()
}
