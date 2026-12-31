use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::System::TaskScheduler::*;
use windows::Win32::System::Variant::VARIANT;
use windows::core::{BSTR, Interface, Result};

pub struct Startup {
    service: ITaskService,
    root: ITaskFolder,
    user: BSTR,
    name: BSTR,
}

impl Startup {
    pub fn connect() -> Result<Self> {
        unsafe {
            let service: ITaskService = CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)?;
            let empty = VARIANT::default();
            service.Connect(&empty, &empty, &empty, &empty)?;
            let root = service.GetFolder(&BSTR::from("\\"))?;
            let domain = service.ConnectedDomain()?;
            let account = service.ConnectedUser()?;
            let user = BSTR::from(format!(r"{domain}\{account}"));
            let name = BSTR::from(format!("goat - {domain} - {account}"));
            Ok(Self { service, root, user, name })
        }
    }

    fn task(&self) -> Result<Option<IRegisteredTask>> {
        match unsafe { self.root.GetTask(&self.name) } {
            Ok(task) => Ok(Some(task)),
            Err(e) if e.code() == ERROR_FILE_NOT_FOUND.to_hresult() => Ok(None),
            Err(e) => Err(e),
        }
    }

    pub fn enabled(&self) -> Result<bool> {
        let Some(task) = self.task()? else { return Ok(false) };
        Ok(unsafe { task.Enabled()? }.as_bool())
    }

    pub fn remove(&self) -> Result<()> {
        if self.task()?.is_some() {
            unsafe { self.root.DeleteTask(&self.name, 0)? };
        }
        Ok(())
    }

    fn definition(&self, exe: &std::path::Path) -> Result<ITaskDefinition> {
        use std::os::windows::ffi::OsStrExt;
        let path = BSTR::from_wide(&exe.as_os_str().encode_wide().collect::<Vec<_>>());
        unsafe {
            let task = self.service.NewTask(0)?;
            let principal = task.Principal()?;
            principal.SetUserId(&self.user)?;
            principal.SetLogonType(TASK_LOGON_INTERACTIVE_TOKEN)?;
            principal.SetRunLevel(TASK_RUNLEVEL_LUA)?;
            let trigger: ILogonTrigger = task.Triggers()?.Create(TASK_TRIGGER_LOGON)?.cast()?;
            trigger.SetUserId(&self.user)?;
            let action: IExecAction = task.Actions()?.Create(TASK_ACTION_EXEC)?.cast()?;
            action.SetPath(&path)?;
            let settings = task.Settings()?;
            settings.SetDisallowStartIfOnBatteries(false.into())?;
            settings.SetStopIfGoingOnBatteries(false.into())?;
            settings.SetExecutionTimeLimit(&BSTR::from("PT0S"))?;
            settings.SetMultipleInstances(TASK_INSTANCES_IGNORE_NEW)?;
            settings.SetPriority(5)?;
            Ok(task)
        }
    }

    pub fn register(&self, exe: &std::path::Path) -> Result<()> {
        let task = self.definition(exe)?;
        unsafe {
            let empty = VARIANT::default();
            self.root.RegisterTaskDefinition(&self.name, &task, TASK_CREATE_OR_UPDATE.0, &VARIANT::from(self.user.clone()), &empty, TASK_LOGON_INTERACTIVE_TOKEN, &empty)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};

    #[test]
    fn logon_is_interactive_limited_and_battery_safe() -> Result<()> {
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
            let result = check_definition();
            CoUninitialize();
            result
        }
    }

    fn check_definition() -> Result<()> {
        let startup = Startup::connect()?;
        let path = std::path::Path::new(r"C:\Test folder\goat.exe");
        let task = startup.definition(path)?;
        unsafe {
            let principal = task.Principal()?;
            let mut level = TASK_RUNLEVEL_HIGHEST;
            let mut logon = TASK_LOGON_NONE;
            principal.RunLevel(&mut level)?;
            principal.LogonType(&mut logon)?;
            assert_eq!(level, TASK_RUNLEVEL_LUA);
            assert_eq!(logon, TASK_LOGON_INTERACTIVE_TOKEN);
            let settings = task.Settings()?;
            let mut disabled = true.into();
            settings.DisallowStartIfOnBatteries(&mut disabled)?;
            assert!(!disabled.as_bool());
            settings.StopIfGoingOnBatteries(&mut disabled)?;
            assert!(!disabled.as_bool());
            let mut text = BSTR::new();
            let trigger: ILogonTrigger = task.Triggers()?.get_Item(1)?.cast()?;
            trigger.UserId(&mut text)?;
            assert_eq!(text, startup.user);
            let action: IExecAction = task.Actions()?.get_Item(1)?.cast()?;
            let mut target = BSTR::new();
            action.Path(&mut target)?;
            assert_eq!(target.to_string(), path.to_string_lossy());
        }
        Ok(())
    }
}
