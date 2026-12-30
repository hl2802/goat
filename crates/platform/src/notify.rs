//! Notifications that other apps show.
use crate::sqlite::Db;
use crate::Post;
use goat_core::hubs::{NotifySnapshot, NotifySummary, SubscriberHub};
use goat_core::looks::Looks;
use goat_core::toast::{face, lines, link, Face};
use std::collections::HashSet;
use std::ffi::CStr;
use std::fs::File;
use std::path::PathBuf;
use std::sync::mpsc::{channel, sync_channel, RecvTimeoutError, Sender, SyncSender, TrySendError};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime};
use windows::core::*;
use windows::UI::Notifications::Management::*;
use windows::UI::Notifications::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub id: u32,
    pub app: String,
    pub aumid: String,
    pub title: String,
    pub body: String,
    /// Seconds since 1970, UTC.
    pub at: i64,
    pub face: Option<Face>,
    /// Where a click leads, when the notification says so itself.
    pub link: Option<String>,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// Windows does not let us read them.
    Denied,
    /// Everything there is, and which of it is new.
    All(Vec<Note>, Vec<u32>),
}
#[derive(Clone, Copy, Debug)]
pub enum Cmd {
    Look,
    Remove(u32),
    Clear,
}

/// The list that Windows itself keeps.
fn database() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(r"Microsoft\Windows\Notifications\wpndatabase.db"))
}
type Stamp = (u64, SystemTime);
/// Changes whenever a notification comes or goes, and costs next to nothing to ask for. The time in the
/// folder lags behind, only an open file tells the real one.
fn stamp() -> Option<(Stamp, Option<Stamp>)> {
    let of = |p: PathBuf| {
        let m = File::open(p).ok()?.metadata().ok()?;
        Some((m.len(), m.modified().ok()?))
    };
    let db = database()?;
    // New entries go to a second file first, which is not always there.
    Some((of(db.clone())?, of(db.with_extension("db-wal"))))
}

/// Read them from the list that Windows itself keeps. The official way to the words of a notification brings
/// some builds of Windows 11 down, along with whoever asked, as soon as there are three of them. It also leaves
/// out the pictures. `None` when the list cannot be read or looks different than expected. `known` are those
/// from the last time.
fn read(ids: &[u32], known: &[Note]) -> Option<Vec<Note>> {
    const ONE: &CStr = c"SELECT n.Payload, h.PrimaryId, n.ArrivalTime FROM Notification n JOIN NotificationHandler h ON h.RecordId = n.HandlerId WHERE n.Id = ?1 ORDER BY n.ArrivalTime DESC LIMIT 1";
    let db = Db::open(&database()?)?;
    let mut out = vec![];
    for id in ids {
        let Some([xml, sender, at]) = db.rows(ONE, *id as i64)?.pop().and_then(|r| <[String; 3]>::try_from(r).ok()) else { continue };
        let mut lines = lines(&xml);
        let title = if lines.is_empty() { String::new() } else { lines.remove(0) };
        out.push(Note {
            id: *id,
            app: known.iter().find(|n| n.aumid == sender).map_or_else(|| crate::apps::sender_name(&sender), |n| n.app.clone()),
            aumid: sender,
            title,
            body: lines.join("\n"),
            at: at.parse::<i64>().unwrap_or(0) / 10_000_000 - 11_644_473_600,
            face: face(&xml),
            link: link(&xml),
        });
    }
    Some(out)
}
/// The official way, in case the other one stops working.
fn ask(n: &UserNotification) -> Result<Note> {
    // Windows does not say who sent it when the program was not installed as a package.
    let info = n.AppInfo().ok();
    let mut lines = vec![];
    for b in n.Notification()?.Visual()?.Bindings()? {
        for t in b.GetTextElements()? {
            let t = t.Text()?.to_string();
            if !t.trim().is_empty() {
                lines.push(t.trim().to_string());
            }
        }
    }
    let title = if lines.is_empty() { String::new() } else { lines.remove(0) };
    Ok(Note {
        id: n.Id()?,
        app: info.as_ref().and_then(|i| i.DisplayInfo().ok()?.DisplayName().ok()).map(|s| s.to_string()).unwrap_or_default(),
        aumid: info.and_then(|i| i.AppUserModelId().ok()).map(|s| s.to_string()).unwrap_or_default(),
        title,
        body: lines.join("\n"),
        at: n.CreationTime()?.UniversalTime / 10_000_000 - 11_644_473_600,
        face: None,
        link: None,
    })
}

/// Removing or clearing a notification through the listener does not always take: Windows keeps handing
/// the same ones back, so they would reappear. We remember the ids the user got rid of and leave them out
/// until Windows drops them for good. `present` are the ids it lists now; `cleared` means the user just
/// cleared everything.
fn still_gone(gone: &mut HashSet<u32>, present: &[u32], cleared: bool) {
    if cleared {
        gone.extend(present.iter().copied());
    }
    // Once Windows forgets one, so do we, so a later notification may reuse its id.
    gone.retain(|id| present.contains(id));
}

const HUB_QUEUE_CAP: usize = 64;

enum HubMsg {
    User(Cmd),
    Wake,
    Stop,
}

/// Handle to the hub-backed notifications worker with a bounded queue and explicit shutdown deadline.
pub struct NotifyHubHandle {
    tx: SyncSender<HubMsg>,
    done: Arc<(Mutex<bool>, Condvar)>,
    thread: Option<JoinHandle<()>>,
    hub: SubscriberHub<NotifySnapshot>,
    activity_id: Option<u64>,
}

impl NotifyHubHandle {
    pub fn send(&self, cmd: Cmd) -> bool {
        match self.tx.try_send(HubMsg::User(cmd)) {
            Ok(()) => true,
            Err(TrySendError::Full(_)) => false,
            Err(TrySendError::Disconnected(_)) => false,
        }
    }

    pub fn is_finished(&self) -> bool {
        *self.done.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Signals shutdown and waits up to `deadline` for the worker thread to exit.
    pub fn shutdown(mut self, deadline: Duration) -> bool {
        if let Some(id) = self.activity_id.take() {
            self.hub.remove_activity_listener(id);
        }
        self.hub.cancel();
        let _ = self.tx.try_send(HubMsg::Stop);
        let (lock, cvar) = &*self.done;
        let guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        let (guard, _) = cvar.wait_timeout_while(guard, deadline, |finished| !*finished).unwrap_or_else(|e| e.into_inner());
        let finished = *guard;
        drop(guard);
        if finished {
            if let Some(handle) = self.thread.take() {
                let _ = handle.join();
            }
        }
        finished
    }
}

impl Drop for NotifyHubHandle {
    fn drop(&mut self) {
        if let Some(id) = self.activity_id.take() {
            self.hub.remove_activity_listener(id);
        }
        let _ = self.tx.try_send(HubMsg::Stop);
    }
}

fn to_snapshot(notes: &[Note], new_ids: &[u32], access_granted: Option<bool>) -> NotifySnapshot {
    let items = notes
        .iter()
        .map(|n| NotifySummary::bounded(n.id, &n.app, &n.aumid, &n.title, &n.body, n.at.saturating_mul(1000), false))
        .collect();
    NotifySnapshot {
        access_granted,
        unread_count: notes.len(),
        dnd: false,
        items,
        new_ids: new_ids.to_vec(),
    }
    .bounded()
}

/// Starts a hub-backed notifications worker that suspends WinRT/SQLite polling
/// whenever `hub.subscriber_count() == 0` and stops on `hub.cancel()` or shutdown.
pub fn start_with_hub(hub: SubscriberHub<NotifySnapshot>, post: Option<Post<Event>>) -> NotifyHubHandle {
    let (tx, rx) = sync_channel::<HubMsg>(HUB_QUEUE_CAP);
    let wake_tx = tx.clone();
    let activity_id = hub.on_activity(Arc::new(move |_| {
        let _ = wake_tx.try_send(HubMsg::Wake);
    }));
    let done = Arc::new((Mutex::new(false), Condvar::new()));
    let done_worker = Arc::clone(&done);
    let hub_worker = hub.clone();

    let thread = std::thread::Builder::new()
        .name("notifications-hub".into())
        .stack_size(512 * 1024)
        .spawn(move || {
            struct DoneGuard(Arc<(Mutex<bool>, Condvar)>);
            impl Drop for DoneGuard {
                fn drop(&mut self) {
                    let (lock, cvar) = &*self.0;
                    *lock.lock().unwrap_or_else(|e| e.into_inner()) = true;
                    cvar.notify_all();
                }
            }
            let _done_guard = DoneGuard(done_worker);
            unsafe {
                let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
            }
            let Ok(l) = UserNotificationListener::Current() else {
                hub_worker.publish(to_snapshot(&[], &[], Some(false)));
                if let Some(p) = &post {
                    p(Event::Denied);
                }
                return;
            };
            let allowed = |s: Result<UserNotificationListenerAccessStatus>| s.is_ok_and(|s| s == UserNotificationListenerAccessStatus::Allowed);
            if !allowed(l.GetAccessStatus()) && !allowed(l.RequestAccessAsync().and_then(|a| a.join())) {
                hub_worker.publish(to_snapshot(&[], &[], Some(false)));
                if let Some(p) = &post {
                    p(Event::Denied);
                }
            }
            let mut last: Vec<Note> = vec![];
            let (mut looked, mut late): (Vec<u32>, u32) = (vec![], 0);
            let mut seen: Option<HashSet<u32>> = None;
            let mut gone: HashSet<u32> = HashSet::new();
            let (mut cleared, mut forced) = (false, false);
            let mut looks = Looks::default();
            loop {
                if hub_worker.is_cancelled() {
                    break;
                }
                if !hub_worker.is_active() {
                    match rx.recv() {
                        Ok(HubMsg::User(Cmd::Remove(id))) => {
                            let _ = l.RemoveNotification(id);
                            gone.insert(id);
                            forced = true;
                            looks.again();
                        }
                        Ok(HubMsg::User(Cmd::Clear)) => {
                            let _ = l.ClearNotifications();
                            (cleared, forced) = (true, true);
                            looks.again();
                        }
                        Ok(HubMsg::User(Cmd::Look)) => looks.again(),
                        Ok(HubMsg::Wake) => looks.again(),
                        Ok(HubMsg::Stop) | Err(_) => break,
                    }
                    continue;
                }
                match rx.recv_timeout(Duration::from_millis(1500)) {
                    Ok(HubMsg::User(Cmd::Remove(id))) => {
                        let _ = l.RemoveNotification(id);
                        gone.insert(id);
                        forced = true;
                        looks.again();
                    }
                    Ok(HubMsg::User(Cmd::Clear)) => {
                        let _ = l.ClearNotifications();
                        (cleared, forced) = (true, true);
                        looks.again();
                    }
                    Ok(HubMsg::User(Cmd::Look)) | Ok(HubMsg::Wake) => looks.again(),
                    Ok(HubMsg::Stop) => break,
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => break,
                }
                while let Ok(extra) = rx.try_recv() {
                    match extra {
                        HubMsg::Stop => return,
                        HubMsg::User(Cmd::Remove(id)) => {
                            let _ = l.RemoveNotification(id);
                            gone.insert(id);
                            forced = true;
                            looks.again();
                        }
                        HubMsg::User(Cmd::Clear) => {
                            let _ = l.ClearNotifications();
                            (cleared, forced) = (true, true);
                            looks.again();
                        }
                        HubMsg::User(Cmd::Look) | HubMsg::Wake => looks.again(),
                    }
                }
                if hub_worker.is_cancelled() || !hub_worker.is_active() {
                    continue;
                }
                if !looks.due(stamp()) {
                    continue;
                }
                if !allowed(l.GetAccessStatus()) {
                    looks.again();
                    continue;
                }
                let Ok(list) = l.GetNotificationsAsync(NotificationKinds::Toast).and_then(|a| a.join()) else {
                    looks.again();
                    continue;
                };
                let ids: Vec<u32> = (&list).into_iter().filter_map(|n| n.Id().ok()).collect();
                still_gone(&mut gone, &ids, cleared);
                cleared = false;
                if !forced && seen.is_some() && ids.len() == looked.len() && ids.iter().all(|i| looked.contains(i)) {
                    continue;
                }
                let mut now = match read(&ids, &last) {
                    Some(v) => v,
                    None if late < 5 => {
                        late += 1;
                        looks.again();
                        continue;
                    }
                    None => list.into_iter().filter_map(|n| ask(&n).ok()).collect(),
                };
                late = if now.len() < ids.len() && late < 5 { late + 1 } else { 0 };
                looked = if late == 0 {
                    ids
                } else {
                    looks.again();
                    vec![]
                };
                forced = false;
                now.retain(|n| !n.title.is_empty() || !n.body.is_empty());
                now.retain(|n| !gone.contains(&n.id));
                now.sort_by_key(|n| std::cmp::Reverse(n.at));
                let ids: HashSet<u32> = now.iter().map(|n| n.id).collect();
                let new = seen.as_ref().map_or(vec![], |s| ids.difference(s).copied().collect());
                seen = Some(ids);
                if now != last {
                    last = now.clone();
                    hub_worker.publish(to_snapshot(&now, &new, Some(true)));
                    if let Some(p) = &post {
                        p(Event::All(now, new));
                    }
                }
            }
        })
        .ok();

    if thread.is_none() {
        let (lock, cvar) = &*done;
        *lock.lock().unwrap_or_else(|e| e.into_inner()) = true;
        cvar.notify_all();
    }

    NotifyHubHandle { tx, done, thread, hub, activity_id }
}

pub fn start(post: Post<Event>) -> Sender<Cmd> {
    let (tx, rx) = channel();
    crate::util::thread("notifications", move || {
        let Ok(l) = UserNotificationListener::Current() else { return post(Event::Denied) };
        let allowed = |s: Result<UserNotificationListenerAccessStatus>| s.is_ok_and(|s| s == UserNotificationListenerAccessStatus::Allowed);
        if !allowed(l.GetAccessStatus()) && !allowed(l.RequestAccessAsync().and_then(|a| a.join())) {
            post(Event::Denied);
        }
        let mut last: Vec<Note> = vec![];
        // What there was at the last look, words or not.
        let (mut looked, mut late): (Vec<u32>, u32) = (vec![], 0);
        let mut seen: Option<HashSet<u32>> = None;
        // The ones the user removed or cleared, kept out until Windows stops listing them.
        let mut gone: HashSet<u32> = HashSet::new();
        // Still to be done, if the look right after it fails.
        let (mut cleared, mut forced) = (false, false);
        let mut looks = Looks::default();
        loop {
            // The change event only works for packaged apps, so look every now and then. Every notification
            // there is costs several calls into another process, so ask first whether anything was written.
            match rx.recv_timeout(Duration::from_millis(1500)) {
                Ok(Cmd::Remove(id)) => {
                    let _ = l.RemoveNotification(id);
                    gone.insert(id);
                    forced = true;
                    looks.again();
                }
                Ok(Cmd::Clear) => {
                    let _ = l.ClearNotifications();
                    (cleared, forced) = (true, true);
                    looks.again();
                }
                Ok(Cmd::Look) => looks.again(),
                Err(RecvTimeoutError::Timeout) => {}
                Err(_) => break,
            }
            // Before the look: what is written during it counts for the next one.
            if !looks.due(stamp()) {
                continue;
            }
            if !allowed(l.GetAccessStatus()) {
                looks.again();
                continue;
            }
            let Ok(list) = l.GetNotificationsAsync(NotificationKinds::Toast).and_then(|a| a.join()) else {
                looks.again();
                continue;
            };
            let ids: Vec<u32> = (&list).into_iter().filter_map(|n| n.Id().ok()).collect();
            still_gone(&mut gone, &ids, cleared);
            cleared = false;
            if !forced && seen.is_some() && ids.len() == looked.len() && ids.iter().all(|i| looked.contains(i)) {
                continue;
            }
            let mut now = match read(&ids, &last) {
                Some(v) => v,
                None if late < 5 => {
                    late += 1;
                    looks.again();
                    continue;
                }
                None => list.into_iter().filter_map(|n| ask(&n).ok()).collect(),
            };
            // One that is not written down yet is there the next time. If it never is, that is that.
            late = if now.len() < ids.len() && late < 5 { late + 1 } else { 0 };
            looked = if late == 0 {
                ids
            } else {
                looks.again();
                vec![]
            };
            forced = false;
            now.retain(|n| !n.title.is_empty() || !n.body.is_empty());
            // Leave out the ones the user got rid of, so a closed panel stays cleared.
            now.retain(|n| !gone.contains(&n.id));
            now.sort_by_key(|n| std::cmp::Reverse(n.at));
            let ids: HashSet<u32> = now.iter().map(|n| n.id).collect();
            // What was there before we started is not news.
            let new = seen.as_ref().map_or(vec![], |s| ids.difference(s).copied().collect());
            seen = Some(ids);
            if now != last {
                last = now.clone();
                post(Event::All(now, new));
            }
        }
    });
    tx
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleared_notifications_stay_gone_until_windows_drops_them() {
        let mut gone = HashSet::new();
        // The user clears while 1, 2 and 3 are listed: all are remembered.
        still_gone(&mut gone, &[1, 2, 3], true);
        assert_eq!(gone, HashSet::from([1, 2, 3]));
        // Windows keeps handing the same ones back: still left out, so the reopened panel is empty.
        still_gone(&mut gone, &[3, 2, 1], false);
        assert_eq!(gone, HashSet::from([1, 2, 3]));
        // Windows finally drops 2: forgotten, the other two stay out.
        still_gone(&mut gone, &[1, 3], false);
        assert_eq!(gone, HashSet::from([1, 3]));
        // A genuinely new notification is not held back.
        still_gone(&mut gone, &[1, 3, 4], false);
        assert!(!gone.contains(&4));
        // Once they all leave, nothing is remembered and an id may be reused.
        still_gone(&mut gone, &[], false);
        assert!(gone.is_empty());
    }

    #[test]
    fn one_removed_notification_does_not_come_back() {
        // The user dismissed 7 while 7 and 8 were listed.
        let mut gone = HashSet::from([7]);
        still_gone(&mut gone, &[7, 8], false);
        assert!(gone.contains(&7), "held back while Windows still lists it");
        still_gone(&mut gone, &[8], false);
        assert!(gone.is_empty(), "forgotten once Windows drops it");
    }

    #[test]
    fn to_snapshot_bounds_and_counts_unread() {
        let notes: Vec<Note> = (0..80)
            .map(|i| Note {
                id: i,
                app: "Mail".into(),
                aumid: "mail.id".into(),
                title: "Hello".into(),
                body: "Body".into(),
                at: 100,
                face: None,
                link: None,
            })
            .collect();
        let snap = to_snapshot(&notes, &[1, 2], Some(true));
        assert_eq!(snap.access_granted, Some(true));
        assert_eq!(snap.unread_count, 80);
        assert_eq!(snap.items.len(), goat_core::hubs::MAX_NOTIFY_ITEMS);
        assert_eq!(snap.new_ids, vec![1, 2]);
    }
}
