//! Saved chats: keeps each one as it goes, titles it, and switches between them.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, MutexGuard};

use koi::agent::Agent;
use koi::chat::Conversation;
use koi::look;
use koi::store::{ChatSummary, Memory, Store};
use koi::transcript::{Author, Line, Transcript};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel, Weak};
use tokio::runtime::Handle;

use crate::attach;
use crate::change_card;
use crate::retry;
use crate::{
    AppWindow, ChatEntry, ChatItem, Chats, Conversing, EntryKind, Preferences, Session, lock,
    screen, show_context, thumbnail,
};

/// Longest title of a chat, in characters.
const TITLE_LENGTH: usize = 48;

/// What names a chat whose first message is only pictures.
const PICTURE_TITLE: &str = "Picture";

/// What is needed to save a chat when one of its turns ends.
pub struct Keeper {
    pub store: Arc<Store>,
    pub agent: Arc<Agent>,
    pub runtime: Handle,
    pub folder: String,
}

impl Keeper {
    /// Saves the chat on screen, giving it an identifier and a title the first time. An
    /// incognito chat is never saved.
    pub fn keep(
        &self,
        window: &AppWindow,
        chat: &mut Option<i64>,
        conversation: &Conversation,
        context_tokens: u64,
    ) {
        if window.get_incognito() {
            return;
        }
        let lines: Vec<Line> = window.get_entries().iter().map(line).collect();
        let Some(request) = first_request(&lines) else {
            return;
        };
        let transcript: Transcript = Transcript {
            lines,
            messages: conversation.turns().to_vec(),
            tainted: self.agent.is_tainted(),
            context_tokens,
        };
        let saved: Result<(), String> = serde_json::to_string(&transcript)
            .map_err(|error: serde_json::Error| error.to_string())
            .and_then(|content: String| {
                self.write(window, chat, &request, &content)
                    .map_err(|error: rusqlite::Error| error.to_string())
            });
        if let Err(error) = saved {
            window.set_error_text(format!("Could not save the chat: {error}").into());
        }
    }

    /// Stores the content of a chat and shows it in the history.
    fn write(
        &self,
        window: &AppWindow,
        chat: &mut Option<i64>,
        request: &str,
        content: &str,
    ) -> rusqlite::Result<()> {
        let id: i64 = match *chat {
            Some(id) => {
                self.store.update_chat(id, &self.folder, content)?;
                id
            }
            None => {
                let title: String = shorten(request);
                let id: i64 = self.store.add_chat(&title, &self.folder, content)?;
                self.name(window, id, request.to_string());
                id
            }
        };
        *chat = Some(id);
        let chats: Chats<'_> = window.global::<Chats>();
        chats.set_current(i32::try_from(id).unwrap_or(-1));
        chats.invoke_refresh();
        Ok(())
    }

    /// Asks for a title that takes the place of the one cut from the first message.
    fn name(&self, window: &AppWindow, id: i64, request: String) {
        let agent: Arc<Agent> = self.agent.clone();
        let store: Arc<Store> = self.store.clone();
        suggest_title(&self.runtime, agent, store, window, id, request);
    }
}

/// Asks the model for a title of a saved chat in the background and saves it. A failure is
/// only shown when the user asked for the title.
fn suggest_title(
    runtime: &Handle,
    agent: Arc<Agent>,
    store: Arc<Store>,
    window: &AppWindow,
    id: i64,
    request: String,
) {
    let handle: Weak<AppWindow> = window.as_weak();
    runtime.spawn(async move {
        let saved: Result<(), String> = agent.title(&request).await.and_then(|title: String| {
            if title.trim().is_empty() {
                return Err("the model gave no title".to_string());
            }
            store
                .rename_chat(id, &shorten(&title))
                .map_err(|error: rusqlite::Error| error.to_string())
        });
        let _ = handle.upgrade_in_event_loop(move |window: AppWindow| {
            let chats: Chats<'_> = window.global::<Chats>();
            let asked: bool = i64::from(chats.get_retitling()) == id;
            if asked {
                chats.set_retitling(-1);
            }
            match saved {
                Ok(()) => chats.invoke_refresh(),
                Err(error) if asked => {
                    window.set_error_text(format!("Could not rename the chat: {error}").into());
                }
                Err(_) => {}
            }
        });
    });
}

/// The first message of the user, or what names a chat that starts with only pictures.
fn first_request(lines: &[Line]) -> Option<String> {
    lines
        .iter()
        .find(|line: &&Line| line.author == Author::User)
        .map(|line: &Line| {
            if line.text.is_empty() {
                PICTURE_TITLE.to_string()
            } else {
                line.text.clone()
            }
        })
}

/// First line of `text` without quotes or a final period, cut to the length of a title.
fn shorten(text: &str) -> String {
    let first: &str = text.trim().lines().next().unwrap_or_default();
    let clean: &str = first
        .trim_matches(|character: char| "\"'*#. ".contains(character))
        .trim();
    cut(clean)
}

/// `title` cut to the length of a title, marked when something was left out.
fn cut(title: &str) -> String {
    if title.chars().count() <= TITLE_LENGTH {
        return title.to_string();
    }
    let kept: String = title.chars().take(TITLE_LENGTH).collect();
    format!("{}…", kept.trim_end())
}

/// A message of the window as it is saved.
fn line(entry: ChatEntry) -> Line {
    let author: Author = match entry.kind {
        EntryKind::User => Author::User,
        EntryKind::Assistant => Author::Assistant,
        EntryKind::Tool => Author::Tool,
        EntryKind::Reminder => Author::Reminder,
        EntryKind::Result => Author::Result,
    };
    Line {
        author,
        text: entry.content.into(),
        rating: entry.rating,
        time: entry.time.into(),
        elapsed: entry.elapsed.into(),
        changes: change_card::saved(&entry.changes),
        steps: entry.steps.iter().map(String::from).collect(),
        pictures: entry
            .pictures
            .iter()
            .filter_map(|picture: slint::Image| thumbnail::saved(&picture))
            .collect(),
    }
}

/// A saved message as the window shows it.
fn entry(line: &Line) -> ChatEntry {
    let kind: EntryKind = match line.author {
        Author::User => EntryKind::User,
        Author::Assistant => EntryKind::Assistant,
        Author::Tool => EntryKind::Tool,
        Author::Reminder => EntryKind::Reminder,
        Author::Result => EntryKind::Result,
    };
    ChatEntry {
        source_window: 0,
        kind,
        content: line.text.as_str().into(),
        rating: line.rating,
        arriving: false,
        time: line.time.as_str().into(),
        elapsed: line.elapsed.as_str().into(),
        changes: change_card::shown(&line.changes),
        steps: ModelRc::new(VecModel::from(
            line.steps
                .iter()
                .map(SharedString::from)
                .collect::<Vec<SharedString>>(),
        )),
        pictures: ModelRc::new(VecModel::from(
            line.pictures
                .iter()
                .filter_map(|picture: &String| thumbnail::restored(picture))
                .collect::<Vec<slint::Image>>(),
        )),
    }
}

/// Stops whatever is going on and leaves an empty chat on screen.
pub fn clear(window: &AppWindow, conversing: &Conversing, workspace: &std::path::Path) {
    if window.get_busy() {
        window.invoke_stop();
    }
    conversing.hush();
    screen::dismiss(window);
    let pinned: Vec<Memory> = conversing.store.pinned_memories().unwrap_or_default();
    let mut session: MutexGuard<'_, Session> = lock(&conversing.session);
    session.turn += 1;
    session.chat = None;
    session.context_tokens = 0;
    show_context(window, 0, conversing.agent.context_tokens());
    session.attachments.clear();
    attach::show(window, &session.attachments);
    window.set_question_options(ModelRc::default());
    session.conversation.replace_memories(workspace, &pinned);
    session.conversation.resume(Vec::new());
    conversing.agent.set_tainted(false);
    show(window, &[]);
    window.set_error_text(SharedString::new());
    window.global::<Chats>().set_current(-1);
}

/// Turns the incognito chat on or off, in the window and for the tools.
fn set_incognito(window: &AppWindow, conversing: &Conversing, incognito: bool) {
    conversing.agent.set_incognito(incognito);
    window.set_incognito(incognito);
}

/// Replaces the messages of the window.
fn show(window: &AppWindow, lines: &[Line]) {
    let entries: ModelRc<ChatEntry> = window.get_entries();
    if let Some(model) = entries.as_any().downcast_ref::<VecModel<ChatEntry>>() {
        model.set_vec(lines.iter().map(entry).collect::<Vec<ChatEntry>>());
    }
}

/// What the history page needs to work on the saved chats.
struct History {
    conversing: Conversing,
    workspace: PathBuf,
    chosen: RefCell<BTreeSet<i64>>,
}

impl History {
    /// Lists the saved chats that match what is searched, newest first.
    fn list(&self, window: &AppWindow) {
        let query: SharedString = window.global::<Chats>().get_query();
        let deleted: Vec<String> = self.conversing.store.deleted_chat_titles();
        let page: Chats<'_> = window.global::<Chats>();
        page.set_deleted_count(i32::try_from(deleted.len()).unwrap_or(i32::MAX));
        page.set_deleted(deleted.into_iter().next().unwrap_or_default().into());
        self.grow_koi(window);
        match self.conversing.store.search_chats(&query) {
            Ok(chats) => {
                self.show_chosen(window, &chats);
                let chosen: BTreeSet<i64> = self.chosen.borrow().clone();
                let mut previous: Option<(bool, String)> = None;
                let items: Vec<ChatItem> = chats
                    .into_iter()
                    .map(|chat: ChatSummary| {
                        let group: (bool, String) = if chat.pinned {
                            (true, String::new())
                        } else {
                            (false, chat.date.clone())
                        };
                        let first_of_group: bool = previous.as_ref() != Some(&group);
                        previous = Some(group);
                        ChatItem {
                            id: i32::try_from(chat.id).unwrap_or(-1),
                            title: chat.title.into(),
                            date: chat.date.into(),
                            age: i32::try_from(chat.age).unwrap_or_default(),
                            first_of_group,
                            pinned: chat.pinned,
                            chosen: chosen.contains(&chat.id),
                        }
                    })
                    .collect();
                window
                    .global::<Chats>()
                    .set_items(ModelRc::new(VecModel::from(items)));
            }
            Err(error) => {
                window.set_error_text(format!("Could not read the history: {error}").into());
            }
        }
    }

    /// Forgets the chosen chats that are no longer listed, so that nothing out of sight is
    /// acted on, and tells the page about the rest.
    fn show_chosen(&self, window: &AppWindow, listed: &[ChatSummary]) {
        let mut chosen: std::cell::RefMut<'_, BTreeSet<i64>> = self.chosen.borrow_mut();
        chosen.retain(|id: &i64| listed.iter().any(|chat: &ChatSummary| chat.id == *id));
        let marked: Vec<&ChatSummary> = listed
            .iter()
            .filter(|chat: &&ChatSummary| chosen.contains(&chat.id))
            .collect();
        let page: Chats<'_> = window.global::<Chats>();
        page.set_chosen_count(i32::try_from(marked.len()).unwrap_or(i32::MAX));
        page.set_chosen_pinned(
            !marked.is_empty() && marked.iter().all(|chat: &&ChatSummary| chat.pinned),
        );
        let only: Option<&&ChatSummary> = marked.first().filter(|_| marked.len() == 1);
        page.set_chosen_id(only.map_or(-1, |chat: &&ChatSummary| {
            i32::try_from(chat.id).unwrap_or(-1)
        }));
        page.set_chosen_title(only.map_or_else(SharedString::new, |chat: &&ChatSummary| {
            chat.title.as_str().into()
        }));
    }

    /// Starts organizing the history with one chat already chosen.
    fn organize(&self, window: &AppWindow, id: i64) {
        *self.chosen.borrow_mut() = BTreeSet::from([id]);
        let page: Chats<'_> = window.global::<Chats>();
        page.set_renaming(-1);
        page.set_organizing(true);
        self.list(window);
    }

    /// Chooses a chat, or leaves it out if it was chosen.
    fn choose(&self, window: &AppWindow, id: i64) {
        {
            let mut chosen: std::cell::RefMut<'_, BTreeSet<i64>> = self.chosen.borrow_mut();
            if !chosen.remove(&id) {
                chosen.insert(id);
            }
        }
        window.global::<Chats>().set_renaming(-1);
        self.list(window);
    }

    /// Goes back to the history with nothing chosen.
    fn finish(&self, window: &AppWindow) {
        self.chosen.borrow_mut().clear();
        let page: Chats<'_> = window.global::<Chats>();
        page.set_renaming(-1);
        page.set_organizing(false);
        self.list(window);
    }

    /// Sizes the koi after the number of saved chats.
    fn grow_koi(&self, window: &AppWindow) {
        let count: usize = self.conversing.store.chat_count().unwrap_or_default();
        let preferences: Preferences<'_> = window.global::<Preferences>();
        preferences.set_saved_chats(i32::try_from(count).unwrap_or(i32::MAX));
        preferences.set_koi_scale(look::size_factor(count));
    }

    /// Reads what was saved of a chat.
    fn transcript(&self, id: i64) -> Option<Transcript> {
        self.conversing
            .store
            .chat(id)
            .ok()
            .flatten()
            .and_then(|content: String| serde_json::from_str(&content).ok())
    }

    /// Gives a chat the title that the user wrote, unless it is blank.
    fn rename(&self, window: &AppWindow, id: i64, title: &str) {
        let title: &str = title.trim();
        if title.is_empty() {
            return;
        }
        if let Err(error) = self.conversing.store.rename_chat(id, &cut(title)) {
            window.set_error_text(format!("Could not rename the chat: {error}").into());
        }
        self.list(window);
    }

    /// Pins the chosen chats to the top of the history or unpins them.
    fn pin_chosen(&self, window: &AppWindow, pinned: bool) {
        for id in self.chosen.borrow().iter() {
            if let Err(error) = self.conversing.store.set_chat_pinned(*id, pinned) {
                window.set_error_text(format!("Could not pin the chat: {error}").into());
            }
        }
        self.list(window);
    }

    /// Asks the model for a new title of a chat, one chat at a time.
    fn retitle(&self, window: &AppWindow, id: i64) {
        let chats: Chats<'_> = window.global::<Chats>();
        if chats.get_retitling() >= 0 {
            return;
        }
        let Some(request) = self
            .transcript(id)
            .and_then(|transcript: Transcript| first_request(&transcript.lines))
        else {
            window.set_error_text("Could not open the chat".into());
            return;
        };
        chats.set_retitling(i32::try_from(id).unwrap_or(-1));
        suggest_title(
            &self.conversing.runtime,
            self.conversing.agent.clone(),
            self.conversing.store.clone(),
            window,
            id,
            request,
        );
    }

    /// Puts a saved chat back on screen so that it can be continued.
    fn open(&self, window: &AppWindow, id: i64) {
        let Some(transcript) = self.transcript(id) else {
            window.set_error_text("Could not open the chat".into());
            return;
        };
        clear(window, &self.conversing, &self.workspace);
        set_incognito(window, &self.conversing, false);
        let mut session: MutexGuard<'_, Session> = lock(&self.conversing.session);
        session.chat = Some(id);
        session.conversation.resume(transcript.messages);
        session.context_tokens = transcript.context_tokens;
        show_context(
            window,
            transcript.context_tokens,
            self.conversing.agent.context_tokens(),
        );
        self.conversing.agent.set_tainted(transcript.tainted);
        show(window, &transcript.lines);
        window.invoke_slide_chat_in();
        retry::offer(window, &session.conversation);
        window
            .global::<Chats>()
            .set_current(i32::try_from(id).unwrap_or(-1));
    }

    /// Puts the latest deleted chat back in the history.
    fn restore(&self, window: &AppWindow) {
        if let Err(error) = self.conversing.store.restore_chats() {
            window.set_error_text(format!("Could not restore the chat: {error}").into());
        }
        self.list(window);
    }

    /// Deletes the chosen chats, clearing the screen if the one shown is among them.
    fn remove_chosen(&self, window: &AppWindow) {
        let ids: Vec<i64> = self.chosen.borrow().iter().copied().collect();
        if ids.is_empty() {
            return;
        }
        let shown: Option<i64> = lock(&self.conversing.session).chat;
        if shown.is_some_and(|id: i64| ids.contains(&id)) {
            clear(window, &self.conversing, &self.workspace);
        }
        if let Err(error) = self.conversing.store.delete_chats(&ids) {
            window.set_error_text(format!("Could not delete the chat: {error}").into());
        }
        self.finish(window);
    }
}

/// Reacts to the new chat button and to the controls of the history page.
pub fn connect(window: &AppWindow, conversing: Conversing, workspace: PathBuf) {
    let history: Rc<History> = Rc::new(History {
        conversing,
        workspace,
        chosen: RefCell::default(),
    });
    history.grow_koi(window);
    let chats: Chats<'_> = window.global::<Chats>();

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<History> = history.clone();
    chats.on_refresh(move || {
        if let Some(window) = handle.upgrade() {
            shared.list(&window);
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<History> = history.clone();
    chats.on_start(move || {
        if let Some(window) = handle.upgrade()
            && window.get_voice_mode() == crate::VoiceMode::Idle
        {
            clear(&window, &shared.conversing, &shared.workspace);
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<History> = history.clone();
    chats.on_open(move |id: i32| {
        if let Some(window) = handle.upgrade()
            && window.get_voice_mode() == crate::VoiceMode::Idle
        {
            shared.open(&window, i64::from(id));
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<History> = history.clone();
    chats.on_restore(move || {
        if let Some(window) = handle.upgrade() {
            shared.restore(&window);
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<History> = history.clone();
    chats.on_rename(move |id: i32, title: SharedString| {
        if let Some(window) = handle.upgrade() {
            shared.rename(&window, i64::from(id), &title);
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<History> = history.clone();
    chats.on_organize(move |id: i32| {
        if let Some(window) = handle.upgrade() {
            shared.organize(&window, i64::from(id));
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<History> = history.clone();
    chats.on_choose(move |id: i32| {
        if let Some(window) = handle.upgrade() {
            shared.choose(&window, i64::from(id));
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<History> = history.clone();
    chats.on_finish(move || {
        if let Some(window) = handle.upgrade() {
            shared.finish(&window);
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<History> = history.clone();
    chats.on_pin_chosen(move |pinned: bool| {
        if let Some(window) = handle.upgrade() {
            shared.pin_chosen(&window, pinned);
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<History> = history.clone();
    chats.on_retitle(move |id: i32| {
        if let Some(window) = handle.upgrade() {
            shared.retitle(&window, i64::from(id));
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    let shared: Rc<History> = history.clone();
    window.on_toggle_incognito(move || {
        if let Some(window) = handle.upgrade()
            && window.get_voice_mode() == crate::VoiceMode::Idle
        {
            let incognito: bool = !window.get_incognito();
            clear(&window, &shared.conversing, &shared.workspace);
            set_incognito(&window, &shared.conversing, incognito);
        }
    });

    let handle: Weak<AppWindow> = window.as_weak();
    chats.on_remove_chosen(move || {
        if let Some(window) = handle.upgrade()
            && window.get_voice_mode() == crate::VoiceMode::Idle
        {
            history.remove_chosen(&window);
        }
    });
}
