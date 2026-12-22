//! Settings → AI: the interfaces a person has added, and the commands that use them.

use super::{bare_button, card, label, minor, row, rule};
use crate::ai::{self, Command, Detected, Preset, Protocol, Provider, MAX_COMMANDS};
use crate::icons::Glyph;
use crate::model::Settings;
use crate::theme::{self, Palette};
use crate::{net, secrets, widgets};
use egui::{Align, Align2, Context, CursorIcon, Layout, Response, RichText, Sense, Stroke, Ui};
use std::sync::mpsc::{self, Receiver, TryRecvError};

enum Outcome {
    Detected(Result<Detected, String>),
    Tested(Result<String, String>),
    Saved(Result<Provider, String>),
}

/// The interface being added or changed. Nothing is saved until the person says so.
struct Form {
    draft: Provider,
    /// As saved, when changing an interface that exists.
    saved: Option<Provider>,
    /// Typed here and not yet in the keychain. Never shown, logged or written to settings.
    key: String,
    forget_key: bool,
    models: Vec<String>,
    show_models: bool,
    job: Option<Receiver<Outcome>>,
    /// The job is a save, which must not be abandoned between the keychain and settings.
    saving: bool,
    note: Option<(String, bool)>,
    confirm_delete: bool,
}

#[derive(Default)]
enum View {
    #[default]
    List,
    Pick,
    Edit(Box<Form>),
}

#[derive(Default)]
pub struct AiPage {
    view: View,
    /// The command whose prompt is open.
    command: Option<String>,
    confirm_defaults: bool,
    magpie: Option<bool>,
    magpie_job: Option<Receiver<bool>>,
    leftover: Option<Receiver<String>>,
    note: Option<(String, bool)>,
}

fn spawn<T: Send + 'static>(
    ctx: &Context,
    work: impl FnOnce() -> T + Send + 'static,
) -> Option<Receiver<T>> {
    let (tx, rx) = mpsc::channel();
    let ctx = ctx.clone();
    std::thread::Builder::new()
        .name("popbar-ai-settings".into())
        .spawn(move || {
            let _ = tx.send(work());
            ctx.request_repaint_of(egui::ViewportId::ROOT);
        })
        .ok()
        .map(|_| rx)
}

/// The value once it is there; `None` in the slot afterwards.
fn ready<T>(slot: &mut Option<Receiver<T>>) -> Option<T> {
    match slot.as_ref()?.try_recv() {
        Ok(value) => {
            *slot = None;
            Some(value)
        }
        Err(TryRecvError::Empty) => None,
        Err(TryRecvError::Disconnected) => {
            *slot = None;
            None
        }
    }
}

fn tail(key: &str) -> String {
    let count = key.chars().count();
    if count >= 12 {
        key.chars().skip(count - 4).collect()
    } else {
        "已保存".into()
    }
}

impl Form {
    fn new(preset: Option<&Preset>) -> Self {
        let draft = match preset {
            Some(preset) => Provider {
                id: ai::new_id(),
                preset: preset.id.into(),
                name: preset.name.into(),
                protocol: preset.protocol,
                base_url: preset.base_url.into(),
                ..Default::default()
            },
            None => Provider {
                id: ai::new_id(),
                preset: ai::CUSTOM.into(),
                ..Default::default()
            },
        };
        Self::with(draft, None)
    }

    fn with(draft: Provider, saved: Option<Provider>) -> Self {
        Self {
            draft,
            saved,
            key: String::new(),
            forget_key: false,
            models: Vec::new(),
            show_models: false,
            job: None,
            saving: false,
            note: None,
            confirm_delete: false,
        }
    }

    /// A saved key only ever goes to the address it was saved for.
    fn saved_key_usable(&self) -> bool {
        !self.forget_key
            && self.saved.as_ref().is_some_and(|saved| {
                !saved.key_tail.is_empty()
                    && ai::origin(&saved.base_url).is_some()
                    && ai::origin(&saved.base_url) == ai::origin(&self.draft.base_url)
            })
    }

    fn saving(&self) -> bool {
        self.saving && self.job.is_some()
    }

    /// The address, protocol or key changed: an answer about the old one means nothing now.
    fn outdated(&mut self) {
        self.job = None;
        self.note = None;
    }

    fn local(&self) -> bool {
        net::host(&self.draft.base_url).is_some_and(net::is_local)
    }

    /// The interface and its key, for a check on a worker thread.
    fn material(&self) -> (Provider, String, bool) {
        (
            self.draft.clone(),
            self.key.trim().to_owned(),
            self.saved_key_usable(),
        )
    }

    fn run(
        &mut self,
        ctx: &Context,
        doing: &str,
        work: impl FnOnce(Provider, String) -> Outcome + Send + 'static,
        failed: fn(String) -> Outcome,
    ) {
        let (provider, typed, saved) = self.material();
        self.note = Some((doing.to_owned(), true));
        self.job = spawn(ctx, move || {
            let key = if typed.is_empty() && saved {
                let origin = ai::origin(&provider.base_url).unwrap_or_default();
                match secrets::get(&provider.id, &origin) {
                    Ok(key) => key.unwrap_or_default(),
                    Err(error) => return failed(error),
                }
            } else {
                typed
            };
            work(provider, key)
        });
        if self.job.is_none() {
            self.note = Some(("无法启动检查，请重试".into(), false));
        }
    }

    fn detect(&mut self, ctx: &Context) {
        self.run(
            ctx,
            "正在读取模型…",
            |provider, key| Outcome::Detected(ai::detect(&provider, &key)),
            |error| Outcome::Detected(Err(error)),
        );
    }

    fn test(&mut self, ctx: &Context) {
        self.run(
            ctx,
            "正在测试…",
            |provider, key| Outcome::Tested(ai::test(&provider, key)),
            |error| Outcome::Tested(Err(error)),
        );
    }

    /// Why this cannot be saved yet.
    fn problem(&self) -> Option<String> {
        if let Err(error) = ai::chat_url(self.draft.protocol, &self.draft.base_url) {
            return Some(error);
        }
        if self.draft.model.trim().is_empty() {
            return Some("请选择或填写模型".into());
        }
        None
    }

    fn save(&mut self, ctx: &Context) {
        let mut provider = self.draft.clone();
        provider.model = provider.model.trim().to_owned();
        // Without `?key=…` and the like: an address with a key in it must not reach the file.
        provider.base_url = match ai::clean_base(&provider.base_url) {
            Ok(base) => base,
            Err(error) => {
                self.note = Some((error, false));
                return;
            }
        };
        let origin = ai::origin(&provider.base_url).unwrap_or_default();
        provider.name = provider.name.trim().to_owned();
        if provider.name.is_empty() {
            provider.name = net::host(&provider.base_url).unwrap_or("自定义").to_owned();
        }
        let key = self.key.trim().to_owned();
        let had_key = self.saved.as_ref().is_some_and(|s| !s.key_tail.is_empty());
        let keep = self.saved_key_usable();
        self.note = Some(("正在保存…".into(), true));
        self.saving = true;
        self.job = spawn(ctx, move || {
            let stored = if !key.is_empty() {
                provider.key_tail = tail(&key);
                secrets::set(&provider.id, Some((&origin, &key)))
            } else if had_key && !keep {
                provider.key_tail.clear();
                secrets::set(&provider.id, None)
            } else {
                Ok(())
            };
            Outcome::Saved(stored.map(|()| provider))
        });
    }
}

impl AiPage {
    pub fn open_first(&mut self, settings: &Settings) {
        if let Some(provider) = settings.ai.active() {
            let mut form = Form::with(provider.clone(), Some(provider.clone()));
            form.models = ["deepseek-chat", "deepseek-reasoner"]
                .map(str::to_owned)
                .into();
            self.view = View::Edit(Box::new(form));
        }
    }

    /// Open one interface, where a failed answer can be put right.
    pub fn open(&mut self, settings: &Settings, id: &str) {
        if self.saving() {
            return;
        }
        if let Some(provider) = settings.ai.providers.iter().find(|p| p.id == id) {
            let form = Form::with(provider.clone(), Some(provider.clone()));
            self.view = View::Edit(Box::new(form));
        }
    }

    pub fn pick(&mut self) {
        self.view = View::Pick;
    }

    /// Before quitting: a key that reached the keychain needs its address in the settings.
    /// Not for ever, as macOS may be asking the person a question they never answer; the
    /// key is then refused for the old address, never sent there.
    pub fn finish_saving(&mut self, settings: &mut Settings) -> bool {
        let View::Edit(form) = &mut self.view else {
            return false;
        };
        if !form.saving() {
            return false;
        }
        let wait = std::time::Duration::from_secs(5);
        let done = form.job.take().and_then(|job| job.recv_timeout(wait).ok());
        let Some(Outcome::Saved(Ok(provider))) = done else {
            return false;
        };
        settings.put_provider(provider);
        self.view = View::List;
        true
    }

    fn saving(&self) -> bool {
        matches!(&self.view, View::Edit(form) if form.saving())
    }

    /// Step back out of a form or an open prompt.
    pub fn cancel(&mut self) -> bool {
        if self.saving() {
            return true;
        }
        if !matches!(self.view, View::List) {
            self.view = View::List;
            return true;
        }
        self.command.take().is_some()
    }

    /// Take in finished background work. Returns whether the settings changed.
    pub fn poll(&mut self, settings: &mut Settings) -> bool {
        if let Some(found) = ready(&mut self.magpie_job) {
            self.magpie = Some(found);
        }
        if let Some(problem) = ready(&mut self.leftover).filter(|p| !p.is_empty()) {
            self.note = Some((problem, false));
        }
        let View::Edit(form) = &mut self.view else {
            return false;
        };
        let outcome = ready(&mut form.job);
        form.saving &= form.job.is_some();
        match outcome {
            None => {}
            Some(Outcome::Detected(Ok(found))) => {
                form.note = Some((format!("找到 {} 个模型，请选择", found.models.len()), true));
                form.draft.protocol = found.protocol;
                form.draft.base_url = found.base_url;
                form.models = found.models;
                form.show_models = true;
            }
            Some(Outcome::Tested(Ok(text))) => form.note = Some((text, true)),
            Some(Outcome::Detected(Err(error)) | Outcome::Tested(Err(error))) => {
                form.note = Some((error, false));
            }
            Some(Outcome::Saved(Ok(provider))) => {
                self.note = Some((format!("已保存“{}”", provider.name), true));
                settings.put_provider(provider);
                self.view = View::List;
                return true;
            }
            Some(Outcome::Saved(Err(error))) => {
                form.note = Some((format!("没有保存：{error}"), false));
            }
        }
        false
    }

    /// Forget every interface and key together with the other settings.
    pub fn reset(&mut self, ctx: &Context, had_keys: bool) {
        // A save still on its way would put its key back after the others are gone.
        let pending = match std::mem::take(self).view {
            View::Edit(form) if form.saving() => form.job,
            _ => None,
        };
        if had_keys || pending.is_some() {
            self.leftover = spawn(ctx, move || {
                if let Some(job) = pending {
                    let _ = job.recv();
                }
                secrets::clear().map_or_else(|e| format!("密钥没能清除：{e}"), |()| String::new())
            });
        }
    }

    fn remove(&mut self, ctx: &Context, settings: &mut Settings, provider: &Provider) {
        settings.ai.remove(&provider.id);
        self.note = Some((format!("已删除“{}”", provider.name), true));
        self.view = View::List;
        if !provider.key_tail.is_empty() {
            let id = provider.id.clone();
            self.leftover = spawn(ctx, move || {
                secrets::set(&id, None).map_or_else(
                    |e| format!("接口已删除，但密钥没能删除：{e}"),
                    |()| String::new(),
                )
            });
        }
    }

    pub fn show(&mut self, ui: &mut Ui, settings: &mut Settings, pal: &Palette) -> bool {
        if self.magpie.is_none() && self.magpie_job.is_none() && !secrets::memory_only() {
            self.magpie_job = spawn(ui.ctx(), ai::magpie_running);
        }
        let mut changed = false;
        let view = std::mem::take(&mut self.view);
        self.view = match view {
            View::List => self.list(ui, settings, pal, &mut changed),
            View::Pick => self.pick_preset(ui, pal),
            View::Edit(form) => self.edit(ui, *form, settings, pal, &mut changed),
        };
        if matches!(self.view, View::List) {
            ui.add_space(12.0);
            changed |= self.commands(ui, settings, pal);
        }
        ui.add_space(6.0);
        minor(
            ui,
            "点 AI 命令时，选中的文字会发给所选接口；费用由该服务商收取。密钥只存在这台 Mac 的钥匙串里。",
            pal,
        );
        changed
    }

    fn list(
        &mut self,
        ui: &mut Ui,
        settings: &mut Settings,
        pal: &Palette,
        changed: &mut bool,
    ) -> View {
        let mut next = View::List;
        card(ui, pal, 8, |ui| {
            row(
                ui,
                96.0,
                |ui| {
                    ui.horizontal(|ui| label(ui, "接口", pal));
                },
                |ui| {
                    if widgets::button(ui, "添加接口", settings.ai.providers.is_empty(), pal)
                        .clicked()
                    {
                        next = View::Pick;
                    }
                },
            );
            let active = settings
                .ai
                .active()
                .map(|p| p.id.clone())
                .unwrap_or_default();
            let mut choose = None;
            for provider in &settings.ai.providers {
                rule(ui, pal);
                let chosen = provider.id == active;
                row(
                    ui,
                    52.0,
                    |ui| {
                        if choice(ui, provider, chosen, pal).clicked() && !chosen {
                            choose = Some(provider.id.clone());
                        }
                    },
                    |ui| {
                        if widgets::named_button(
                            ui,
                            "编辑",
                            &format!("编辑{}", provider.name),
                            12.0,
                            false,
                            pal,
                        )
                        .clicked()
                        {
                            next = View::Edit(Box::new(Form::with(
                                provider.clone(),
                                Some(provider.clone()),
                            )));
                        }
                    },
                );
            }
            if let Some(id) = choose {
                settings.ai.active = id;
                self.note = None;
                *changed = true;
            }
            let has_magpie = settings.ai.providers.iter().any(|p| p.preset == ai::MAGPIE);
            if self.magpie == Some(true) && !has_magpie {
                rule(ui, pal);
                row(
                    ui,
                    64.0,
                    |ui| {
                        ui.spacing_mut().item_spacing.y = 3.0;
                        label(ui, "已发现本机 Magpie", pal);
                        minor(ui, "直接使用你在 Magpie 里配置好的模型，不需要密钥", pal);
                    },
                    |ui| {
                        if widgets::button(ui, "使用", true, pal).clicked() {
                            let mut form = Form::new(ai::find_preset(ai::MAGPIE));
                            form.detect(ui.ctx());
                            next = View::Edit(Box::new(form));
                        }
                    },
                );
            } else if settings.ai.providers.is_empty() {
                minor(ui, "添加一个 AI 服务后，浮条上会出现“AI”按钮。", pal);
            }
            if let Some((text, ok)) = &self.note {
                note(ui, text, *ok, pal);
            }
        });
        next
    }

    fn pick_preset(&mut self, ui: &mut Ui, pal: &Palette) -> View {
        let mut next = View::Pick;
        card(ui, pal, 10, |ui| {
            row(
                ui,
                56.0,
                |ui| {
                    ui.horizontal(|ui| label(ui, "选择服务", pal));
                },
                |ui| {
                    if widgets::button(ui, "取消", false, pal).clicked() {
                        next = View::List;
                    }
                },
            );
            ui.add_space(4.0);
            for (title, local) in [("云端服务", false), ("本机服务", true)] {
                minor(ui, title, pal);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
                    for preset in ai::PRESETS.iter().filter(|p| p.local == local) {
                        if widgets::button(ui, preset.name, false, pal).clicked() {
                            let mut form = Form::new(Some(preset));
                            if preset.local {
                                form.detect(ui.ctx());
                            }
                            next = View::Edit(Box::new(form));
                        }
                    }
                });
                ui.add_space(8.0);
            }
            rule(ui, pal);
            row(
                ui,
                72.0,
                |ui| {
                    ui.spacing_mut().item_spacing.y = 3.0;
                    label(ui, "自定义接口", pal);
                    minor(ui, "任何兼容 OpenAI 或 Anthropic 的地址", pal);
                },
                |ui| {
                    if widgets::button(ui, "自定义", true, pal).clicked() {
                        next = View::Edit(Box::new(Form::new(None)));
                    }
                },
            );
        });
        next
    }

    fn edit(
        &mut self,
        ui: &mut Ui,
        mut form: Form,
        settings: &mut Settings,
        pal: &Palette,
        changed: &mut bool,
    ) -> View {
        let busy = form.job.is_some();
        let (mut close, mut delete) = (false, false);
        let preset = ai::find_preset(&form.draft.preset);
        card(ui, pal, 10, |ui| {
            if form.saving() {
                ui.disable();
            }
            ui.spacing_mut().item_spacing.y = 6.0;
            field(ui, "名称", pal, |ui| {
                text(ui, &mut form.draft.name, "例如：公司接口", 40, false)
            });
            field(ui, "协议", pal, |ui| {
                let mut index = usize::from(form.draft.protocol == Protocol::Anthropic);
                let labels = Protocol::ALL.map(Protocol::label);
                if widgets::segmented(ui, "ai-protocol", &mut index, &labels, pal) {
                    form.draft.protocol = Protocol::ALL[index];
                    form.models.clear();
                    form.outdated();
                }
            });
            field(ui, "地址", pal, |ui| {
                let hint = "https://api.example.com/v1";
                if text(ui, &mut form.draft.base_url, hint, 300, false).changed() {
                    form.models.clear();
                    form.outdated();
                }
            });
            if !form.draft.base_url.trim().is_empty() {
                under(ui, |ui| {
                    match ai::chat_url(form.draft.protocol, &form.draft.base_url) {
                        Ok(url) => minor(ui, format!("发送到 {url}"), pal),
                        Err(error) => ui.label(caption(&error).color(pal.warn)),
                    }
                });
            }
            let usable = form.saved_key_usable();
            field(ui, "密钥", pal, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if usable {
                        if widgets::button(ui, "移除", false, pal).clicked() {
                            form.forget_key = true;
                            form.outdated();
                        }
                    } else if let Some(preset) = preset.filter(|p| !p.keys_url.is_empty()) {
                        if widgets::button(ui, "获取…", false, pal)
                            .on_hover_text(preset.keys_url)
                            .clicked()
                        {
                            let _ = std::process::Command::new("/usr/bin/open")
                                .arg(preset.keys_url)
                                .spawn();
                        }
                    }
                    let saved = form.saved.as_ref().map_or("", |s| s.key_tail.as_str());
                    let hint = match (usable, form.local()) {
                        (true, _) if saved == "已保存" => "已保存，留空则不变".to_owned(),
                        (true, _) => format!("已保存（尾号 {saved}），留空则不变"),
                        (false, true) => "本机服务可以留空".to_owned(),
                        (false, false) => "粘贴 API 密钥".to_owned(),
                    };
                    if text(ui, &mut form.key, &hint, 600, true).changed() {
                        form.outdated();
                    }
                });
            });
            let moved = form.saved.as_ref().is_some_and(|s| !s.key_tail.is_empty())
                && !usable
                && !form.forget_key;
            if moved && form.key.is_empty() {
                under(ui, |ui| {
                    ui.label(caption("地址换了，请重新填写密钥").color(pal.warn));
                });
            }
            field(ui, "模型", pal, |ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let read = ui
                        .add_enabled_ui(!busy, |ui| widgets::button(ui, "读取模型", false, pal))
                        .inner
                        .on_hover_text("检测地址和协议，并读取模型列表。不产生费用");
                    if read.clicked() {
                        form.detect(ui.ctx());
                    }
                    let edited = text(ui, &mut form.draft.model, "选择或填写模型名", 160, false);
                    if edited.changed() || edited.gained_focus() {
                        form.show_models = true;
                    }
                });
            });
            if form.show_models && !form.models.is_empty() {
                under(ui, |ui| models(ui, &mut form, pal));
            }
            let problem = form.problem();
            if let Some((text, ok)) = &form.note {
                note(ui, text, *ok, pal);
            }
            rule(ui, pal);
            ui.horizontal(|ui| {
                let can = problem.is_none() && !busy;
                let why = problem.as_deref().unwrap_or("请等待当前检查完成");
                let save =
                    ui.add_enabled_ui(can, |ui| widgets::button(ui, "保存并使用", true, pal));
                if save.inner.on_disabled_hover_text(why).clicked() {
                    form.save(ui.ctx());
                }
                let test = ui.add_enabled_ui(can, |ui| widgets::button(ui, "测试", false, pal));
                if test
                    .inner
                    .on_hover_text("发一句很短的话，会用掉少量额度")
                    .on_disabled_hover_text(why)
                    .clicked()
                {
                    form.test(ui.ctx());
                }
                if widgets::button(ui, "取消", false, pal).clicked() {
                    close = true;
                }
                if form.saved.is_some() {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let title = if form.confirm_delete {
                            "确认删除"
                        } else {
                            "删除"
                        };
                        if widgets::button(ui, title, false, pal).clicked() {
                            delete = form.confirm_delete;
                            form.confirm_delete = true;
                        }
                    });
                }
            });
        });
        if delete {
            if let Some(saved) = &form.saved {
                self.remove(ui.ctx(), settings, saved);
                *changed = true;
            }
            return View::List;
        }
        if close {
            return View::List;
        }
        View::Edit(Box::new(form))
    }

    fn commands(&mut self, ui: &mut Ui, settings: &mut Settings, pal: &Palette) -> bool {
        let mut changed = false;
        card(ui, pal, 8, |ui| {
            let full = settings.ai.commands.len() >= MAX_COMMANDS;
            row(
                ui,
                190.0,
                |ui| {
                    ui.horizontal(|ui| label(ui, "命令", pal));
                },
                |ui| {
                    let add = ui
                        .add_enabled_ui(!full, |ui| widgets::button(ui, "添加命令", false, pal))
                        .inner
                        .on_disabled_hover_text("最多 8 条命令");
                    if add.clicked() {
                        let id = ai::new_id();
                        settings.ai.commands.push(Command {
                            id: id.clone(),
                            name: "新命令".into(),
                            prompt: String::new(),
                        });
                        self.command = Some(id);
                        changed = true;
                    }
                    let title = if self.confirm_defaults {
                        "确认恢复"
                    } else {
                        "恢复默认"
                    };
                    if widgets::button(ui, title, false, pal)
                        .on_hover_text("换回翻译、改写、总结、解释四条，并清除自己加的命令")
                        .clicked()
                    {
                        if self.confirm_defaults {
                            settings.ai.commands = ai::default_commands();
                            self.command = None;
                            changed = true;
                        }
                        self.confirm_defaults = !self.confirm_defaults;
                    }
                },
            );
            let count = settings.ai.commands.len();
            let hotkeys = settings.ai.hotkeys;
            let (mut swap, mut remove) = (None, None);
            for (index, command) in settings.ai.commands.iter_mut().enumerate() {
                rule(ui, pal);
                let open = self.command.as_deref() == Some(command.id.as_str());
                let id = command.id.clone();
                let mut unnamed = false;
                ui.push_id(id, |ui| {
                    row(
                        ui,
                        110.0,
                        |ui| {
                            ui.spacing_mut().item_spacing.y = 3.0;
                            ui.horizontal(|ui| {
                                ui.spacing_mut().interact_size.y = 0.0;
                                label(ui, &command.name, pal);
                                if hotkeys {
                                    minor(ui, format!("⌃⌥{}", index + 1), pal);
                                }
                            });
                            if !open {
                                let line = if command.prompt.trim().is_empty() {
                                    "还没有写提示词"
                                } else {
                                    command.prompt.trim()
                                };
                                ui.add(egui::Label::new(caption(line).color(pal.weak)).truncate());
                            }
                        },
                        |ui| {
                            let title = if open { "完成" } else { "编辑" };
                            let name = format!("{title}{}", command.name);
                            if widgets::named_button(ui, title, &name, 12.0, false, pal).clicked() {
                                self.command = (!open).then(|| command.id.clone());
                                unnamed = command.name.trim().is_empty();
                            }
                            if bare_button(
                                ui,
                                Glyph::Down,
                                "下移",
                                index + 1 < count,
                                "已是最后一条",
                                pal,
                            ) {
                                swap = Some((index, index + 1));
                            }
                            if bare_button(ui, Glyph::Up, "上移", index > 0, "已是第一条", pal)
                            {
                                swap = Some((index, index - 1));
                            }
                        },
                    );
                    if unnamed {
                        command.name = "未命名".into();
                        changed = true;
                    }
                    if open {
                        ui.add_space(4.0);
                        field(ui, "名称", pal, |ui| {
                            changed |=
                                text(ui, &mut command.name, "按钮上的名字", 12, false).changed();
                        });
                        let prompt = ui.add(
                            egui::TextEdit::multiline(&mut command.prompt)
                                .desired_width(f32::INFINITY)
                                .desired_rows(3)
                                .char_limit(4000)
                                .hint_text(
                                    "告诉模型怎么处理选中的文字，例如：翻译成英文，只输出译文。",
                                ),
                        );
                        prompt.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::Role::TextInput, true, "提示词")
                        });
                        changed |= prompt.changed();
                        if widgets::button(ui, "删除这条命令", false, pal).clicked() {
                            remove = Some(index);
                        }
                    }
                });
            }
            rule(ui, pal);
            changed |= super::toggle(
                ui,
                "快捷键直达",
                "选中文字后按 ⌃⌥1、⌃⌥2…，直接执行对应的命令",
                &mut settings.ai.hotkeys,
                true,
                pal,
            );
            if let Some((a, b)) = swap {
                settings.ai.commands.swap(a, b);
                changed = true;
            }
            if let Some(index) = remove {
                settings.ai.commands.remove(index);
                self.command = None;
                changed = true;
            }
        });
        changed
    }
}

fn caption(text: &str) -> RichText {
    RichText::new(text).size(theme::TEXT_CAPTION)
}

fn note(ui: &mut Ui, text: &str, ok: bool, pal: &Palette) {
    ui.label(caption(text).color(if ok { pal.accent } else { pal.warn }));
}

const LABEL_WIDTH: f32 = 38.0;

/// A label and its control on one line, every control starting at the same place.
fn field<R>(ui: &mut Ui, name: &str, pal: &Palette, add: impl FnOnce(&mut Ui) -> R) -> R {
    let width = ui.available_width();
    ui.allocate_ui_with_layout(
        egui::vec2(width, 26.0),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.spacing_mut().interact_size.y = 26.0;
            let (slot, _) = ui.allocate_exact_size(egui::vec2(LABEL_WIDTH, 26.0), Sense::hover());
            ui.painter().text(
                slot.left_center(),
                Align2::LEFT_CENTER,
                name,
                theme::label_font(theme::TEXT_LABEL),
                pal.text,
            );
            add(ui)
        },
    )
    .inner
}

/// A line that belongs to the control above it.
fn under<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.horizontal(|ui| {
        ui.add_space(LABEL_WIDTH + ui.spacing().item_spacing.x);
        ui.vertical(|ui| add(ui)).inner
    })
    .inner
}

fn text(ui: &mut Ui, value: &mut String, hint: &str, limit: usize, secret: bool) -> Response {
    ui.add(
        egui::TextEdit::singleline(value)
            .password(secret)
            .desired_width(ui.available_width().max(60.0))
            .hint_text(hint)
            .align(Align2::LEFT_CENTER)
            .char_limit(limit),
    )
}

/// One interface as a radio choice: a light, its name, and where it sends.
fn choice(ui: &mut Ui, provider: &Provider, chosen: bool, pal: &Palette) -> Response {
    let resp = ui
        .horizontal(|ui| {
            let (dot, _) = ui.allocate_exact_size(egui::vec2(16.0, 30.0), Sense::hover());
            let center = dot.center() - egui::vec2(1.0, 0.0);
            if chosen {
                ui.painter().circle_filled(center, 6.5, pal.accent);
                ui.painter().circle_filled(center, 2.4, pal.on_accent);
            } else {
                ui.painter()
                    .circle_stroke(center, 6.0, Stroke::new(1.2, pal.weak));
            }
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                let name = RichText::new(&provider.name)
                    .font(theme::label_font(theme::TEXT_LABEL))
                    .color(pal.text);
                ui.add(egui::Label::new(name).truncate().selectable(false));
                let at = net::authority(&provider.base_url).unwrap_or("未填写地址");
                let line = caption(&format!("{} · {at}", provider.model)).color(pal.weak);
                ui.add(egui::Label::new(line).truncate().selectable(false));
            });
        })
        .response
        .interact(Sense::click());
    resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::RadioButton, true, chosen, &provider.name)
    });
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    if resp.has_focus() {
        ui.painter().rect_stroke(
            resp.rect.expand(2.0),
            theme::RADIUS_INNER,
            Stroke::new(1.5, pal.accent),
            egui::StrokeKind::Inside,
        );
    }
    resp
}

/// Models that match what is typed. An exact match shows the whole list again.
fn models(ui: &mut Ui, form: &mut Form, pal: &Palette) {
    let typed = form.draft.model.trim().to_lowercase();
    let exact = form.models.iter().any(|m| m.to_lowercase() == typed);
    let shown: Vec<&String> = form
        .models
        .iter()
        .filter(|m| {
            exact
                || typed
                    .split_whitespace()
                    .all(|w| m.to_lowercase().contains(w))
        })
        .collect();
    if shown.is_empty() {
        minor(ui, "列表里没有匹配的模型，会按填写的名字使用", pal);
        return;
    }
    let mut picked = None;
    egui::ScrollArea::vertical()
        .id_salt("ai-models")
        .max_height(118.0)
        .auto_shrink([false, true])
        .show_rows(ui, 22.0, shown.len(), |ui, range| {
            for model in &shown[range] {
                let size = egui::vec2(ui.available_width(), 22.0);
                let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
                let chosen = form.draft.model == **model;
                resp.widget_info(|| {
                    egui::WidgetInfo::selected(egui::Role::Button, true, chosen, model.as_str())
                });
                if chosen {
                    widgets::capsule(ui.painter(), rect.shrink(1.0), theme::RADIUS_INNER, pal);
                } else if resp.hovered() {
                    ui.painter()
                        .rect_filled(rect.shrink(1.0), theme::RADIUS_INNER, pal.hover_bg);
                }
                if resp.hovered() {
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                }
                ui.painter().with_clip_rect(rect).text(
                    rect.left_center() + egui::vec2(8.0, 0.0),
                    Align2::LEFT_CENTER,
                    model,
                    egui::FontId::proportional(theme::TEXT_LABEL),
                    pal.text,
                );
                if resp.clicked() {
                    picked = Some((*model).clone());
                }
            }
        });
    if let Some(model) = picked {
        form.draft.model = model;
        form.show_models = false;
        form.note = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn saved() -> Provider {
        Provider {
            id: "a".into(),
            base_url: "https://api.example.com/v1".into(),
            model: "m".into(),
            key_tail: "1234".into(),
            ..Default::default()
        }
    }

    #[test]
    fn a_saved_key_never_follows_the_interface_to_another_address() {
        let mut form = Form::with(saved(), Some(saved()));
        assert!(form.saved_key_usable());
        form.draft.base_url = "https://api.example.com/v2/chat/completions".into();
        assert!(form.saved_key_usable());
        for elsewhere in [
            "https://api.example.com.evil.net/v1",
            "https://evil.net/v1",
            "https://api.example.com:444/v1",
            "http://api.example.com/v1",
            "",
        ] {
            form.draft.base_url = elsewhere.into();
            assert!(!form.saved_key_usable(), "{elsewhere}");
        }
        assert!(!Form::new(None).saved_key_usable());
    }

    #[test]
    fn saving_keeps_the_key_out_of_the_settings_file() {
        const KEY: &str = "sk-test-0123456789abcdef";
        let ctx = Context::default();
        let mut settings = Settings::fresh();
        let mut page = AiPage::default();
        let mut form = Form::with(saved(), None);
        form.key = format!(" {KEY}\n");
        form.save(&ctx);
        page.view = View::Edit(Box::new(form));
        let started = std::time::Instant::now();
        while !page.poll(&mut settings) {
            assert!(started.elapsed().as_secs() < 5);
            std::thread::yield_now();
        }
        let origin = "https://api.example.com";
        let read = |origin| secrets::get("a", origin);
        assert_eq!(read(origin).unwrap().as_deref(), Some(KEY));
        // An answer window that still has the old address gets no key at all.
        assert!(read("https://evil.net").is_err());
        assert!(read("http://api.example.com").is_err());
        assert_eq!(settings.ai.providers[0].key_tail, "cdef");
        let file = serde_json::to_string(&settings).unwrap();
        assert!(!file.contains(KEY) && !file.contains("sk-test"));
        secrets::set("a", None).unwrap();
        assert_eq!(read(origin).unwrap(), None);
    }

    #[test]
    fn an_address_loses_its_query_before_it_is_saved() {
        let mut form = Form::with(saved(), None);
        form.draft.id = "query".into();
        form.draft.base_url = "https://api.example.com/v1?api_key=sk-hidden".into();
        form.save(&Context::default());
        let saved = form.job.unwrap().recv().unwrap();
        let Outcome::Saved(Ok(provider)) = saved else {
            panic!("nothing was saved")
        };
        assert_eq!(provider.base_url, "https://api.example.com/v1");
    }

    #[test]
    fn late_answers_and_cancelled_saves_cannot_mix_two_interfaces() {
        let mut settings = Settings::fresh();
        let mut page = AiPage::default();
        let mut form = Form::with(saved(), Some(saved()));
        let (tx, rx) = mpsc::channel();
        form.job = Some(rx);
        form.draft.base_url = "https://b.example/v1".into();
        form.outdated();
        let _ = tx.send(Outcome::Detected(Ok(ai::Detected {
            protocol: Protocol::OpenAi,
            base_url: "https://api.example.com/v1".into(),
            models: vec!["a".into()],
        })));
        page.view = View::Edit(Box::new(form));
        page.poll(&mut settings);
        let View::Edit(form) = &mut page.view else {
            panic!("the form stays open")
        };
        assert_eq!(form.draft.base_url, "https://b.example/v1");

        // The keychain already has the new key, so the settings must follow.
        let (tx, rx) = mpsc::channel();
        (form.job, form.saving) = (Some(rx), true);
        assert!(page.cancel() && page.saving());
        page.open(&settings, "a");
        assert!(page.saving());
        tx.send(Outcome::Saved(Ok(saved()))).unwrap();
        assert!(page.poll(&mut settings));
        assert_eq!(settings.ai.providers.len(), 1);

        // Quitting right after 保存 waits for the keychain.
        let mut settings = Settings::fresh();
        let mut form = Form::with(saved(), None);
        form.save(&Context::default());
        page.view = View::Edit(Box::new(form));
        assert!(page.finish_saving(&mut settings));
        assert_eq!(settings.ai.providers.len(), 1);
        assert!(!page.finish_saving(&mut settings));
    }
}
