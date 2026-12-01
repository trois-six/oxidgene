//! A cited source offered as a link to its archive register.

use dioxus::document::Eval;
use dioxus::prelude::*;
use futures_util::StreamExt;
use oxidgene_contract::citation::CitationPatch;
use oxidgene_contract::patch::Patch;
use uuid::Uuid;

use oxidgene_archives::ArchiveTarget;

use super::attach::AttachForm;
use super::find::FindInArchives;
use super::{
    ATTACH_OFFERED, ArchiveAddress, ArchiveLink, ArchiveOffer, ArchivePageRequest, ArchiveRegister,
    ArchiveViewerBridge, ArchiveViewerMessages, ArchiveViewerRequest, AttachSender, Landing,
    LandingBanner, ViewPage, offers_attach,
};
use crate::api::{ApiClient, ApiError};
use crate::i18n::{I18n, use_i18n};
use crate::theme::{Theme, ThemeState, active_theme};

/// The views a reader is attaching, and the register they belong to.
type Attaching = (ArchiveRegister, Vec<ViewPage>);

/// `text`, the rendered citation, as a button acting on `offer`. A register
/// opens on its portal, for every archive alike: in the desktop's archive
/// window, or, on the web, in a new browser tab with a notice beside the
/// button when the lookup has something to say. A portal address opens as
/// it is, the same way. A citation missing its act or locality opens the
/// "Find in the archives" dialog, whose completed parts open the register as
/// above. Plain text where the desktop cannot open a register.
///
/// For an archive whose images OxidGene may use (`display: "iiif"`), and
/// while [`ATTACH_OFFERED`] is on, the reader may attach the cited views as
/// a document of event `event_id`: from the archive window on the desktop,
/// which sends its target back here, and from a button beside the source on
/// the web. What it writes — a document saved, the parts the reader
/// completed written into the citation's page — the views showing the
/// event read again by themselves (docs/architecture.md §5.1).
#[component]
pub fn ArchiveSourceLink(
    tree_id: Uuid,
    offer: ArchiveOffer,
    text: String,
    event_id: Uuid,
    event_label: String,
) -> Element {
    let i18n = use_i18n();
    let theme = try_use_context::<Signal<ThemeState>>();
    let bridge = super::use_archive_viewer_bridge();
    let api = use_context::<ApiClient>();
    let mut notice = use_signal(|| None::<String>);
    let mut finding = use_signal(|| false);
    let mut attaching = use_signal(|| None::<Attaching>);
    // Attaching the views and completing the citation write: offered to whom
    // may (docs/authorization.md §11).
    let permissions = crate::permissions::use_tree_permissions();
    let edits = permissions.can(crate::permissions::Permission::Edit);
    let archive = offer.archive();
    let attachable = offers_attach(archive, ATTACH_OFFERED)
        && permissions.can(crate::permissions::Permission::Create);
    let hint = i18n.t_args("person.source_open_archive", &[("archive", &archive.name)]);

    let received = use_attach_targets(tree_id, &offer, bridge.clone(), attaching);

    if let (ArchiveOffer::Register(link), Some(bridge)) = (&offer, &bridge)
        && !bridge.supports(link)
    {
        return rsx! { "{text}" };
    }

    // Opens a register during the reader's click: the browser opens a tab
    // only then.
    //
    // A plain closure, not a `use_callback`, and it writes no signal before
    // the tab is open. Opening a tab can run the page's pending tasks inside
    // the call, a render among them (WebKit does). Dioxus panics on a render
    // that replaces a callback being called (a `use_callback` running this
    // very call, or the `EventHandler` of the dialog calling it) and on one
    // that creates elements while an event is being delivered. Nothing is
    // borrowed here, and nothing has marked a component for rendering yet.
    let open = {
        let (bridge, api) = (bridge.clone(), api.clone());
        move |link: ArchiveLink| {
            let mut notice = notice;
            if let Some(bridge) = &bridge {
                let attach = offers_attach(link.archive, ATTACH_OFFERED)
                    .then(|| AttachSender::new(received.tx()));
                bridge.open(ArchiveViewerRequest {
                    link,
                    messages: ArchiveViewerMessages::new(&i18n, &active_theme(theme)),
                    attach,
                });
                notice.set(None);
                return;
            }
            open_in_tab(&api, tree_id, link, notice, i18n);
        }
    };

    let on_click = {
        let (offer, bridge, open) = (offer.clone(), bridge.clone(), open.clone());
        move |_| match &offer {
            ArchiveOffer::Register(link) => open(link.clone()),
            ArchiveOffer::Address(address) => {
                open_address(bridge.as_ref(), address, &i18n, &active_theme(theme));
            }
            ArchiveOffer::Find(_) => finding.set(true),
        }
    };
    // On the web, the cited views are attached from beside the source: one
    // lookup on the reader's click.
    let on_attach = {
        let (offer, api) = (offer.clone(), api.clone());
        move |_| {
            let ArchiveOffer::Register(link) = offer.clone() else {
                return;
            };
            notice.set(None);
            let api = api.clone();
            spawn(async move {
                match attachable_views(&api, tree_id, &link).await {
                    Ok(found) => attaching.set(Some(found)),
                    Err(message) => notice.set(Some(message.text(&i18n))),
                }
            });
        }
    };

    // The reader completed the parts of a citation: the register opens
    // first, then the dialog closes and the parts are kept.
    let on_found = {
        let (api, open) = (api.clone(), open);
        move |(link, written): (ArchiveLink, Option<String>)| {
            let kept = written
                .zip(link.citation_id)
                .filter(|_| edits)
                .map(|(written, citation_id)| (citation_id, link.evidence.page.clone(), written));
            open(link);
            finding.set(false);
            if let Some((citation_id, page, written)) = kept {
                let api = api.clone();
                spawn(async move {
                    keep_parts(&api, tree_id, citation_id, page, written).await;
                });
            }
        }
    };

    rsx! {
        button {
            class: "pd-ev-source-link",
            title: "{hint}",
            onclick: on_click,
            "{text}"
        }
        if attachable && bridge.is_none() && matches!(offer, ArchiveOffer::Register(_)) {
            button {
                class: "pd-ev-source-attach",
                r#type: "button",
                onclick: on_attach,
                {i18n.t("archive_viewer.attach")}
            }
        }
        if let Some(message) = notice() {
            span { class: "pd-ev-source-notice", role: "status", "{message}" }
        }
        if let (ArchiveOffer::Find(find), true) = (&offer, finding()) {
            FindInArchives {
                find: find.clone(),
                on_find: on_found,
                on_close: move |()| finding.set(false),
            }
        }
        if let Some((register, pages)) = attaching() {
            AttachForm {
                register,
                pages,
                event: (event_id, event_label.clone()),
                on_close: move |()| attaching.set(None),
            }
        }
    }
}

/// The targets the desktop's archive window sends back when the reader asks
/// to attach the views it shows: each opens the document form here, and
/// brings the application's window forward.
fn use_attach_targets(
    tree_id: Uuid,
    offer: &ArchiveOffer,
    bridge: Option<ArchiveViewerBridge>,
    mut attaching: Signal<Option<Attaching>>,
) -> Coroutine<ArchiveTarget> {
    let offer = offer.clone();
    use_coroutine(move |mut targets: UnboundedReceiver<ArchiveTarget>| {
        let (bridge, offer) = (bridge.clone(), offer.clone());
        async move {
            while let Some(target) = targets.next().await {
                let ArchiveOffer::Register(link) = &offer else {
                    continue;
                };
                if let Some(found) = ArchiveRegister::of(tree_id, link, &target) {
                    attaching.set(Some(found));
                    if let Some(bridge) = &bridge {
                        bridge.focus();
                    }
                }
            }
        }
    })
}

/// Opens `link`'s register in a new browser tab, during the reader's click,
/// and says beside the source what the lookup found.
fn open_in_tab(
    api: &ApiClient,
    tree_id: Uuid,
    link: ArchiveLink,
    notice: Signal<Option<String>>,
    i18n: I18n,
) {
    // Opened now, during the click: see `archive_tab.js`.
    let tab = ArchiveTab::open(&i18n.t("archive_viewer.searching"));
    let mut notice = notice;
    notice.set(None);
    let api = api.clone();
    // The lookup outlives a reader navigating on, so that the tab it opened
    // still reaches its page.
    dioxus::core::spawn_forever(async move {
        let outcome = api
            .archive_target(
                tree_id,
                link.source_id,
                link.citation_id,
                None,
                link.supplied.as_ref(),
            )
            .await;
        let code = outcome.as_ref().err().and_then(ApiError::code);
        let landing = Landing::of(
            &link,
            outcome.map_err(|_| code.as_deref().unwrap_or_default()),
        );
        tab.load(&landing.url);
        // The page may be gone by now; then so is the notice.
        let mut notice = notice;
        if let Ok(mut current) = notice.try_write() {
            *current = landing.notice().map(|banner| banner.text(&i18n));
        }
    });
}

/// Why no views can be attached, said beside the source.
enum Unattachable {
    /// The lookup ended elsewhere than on views with images: its landing's
    /// notice, if it has one.
    Landing(Option<LandingBanner>),
    /// It failed, with this code.
    Failed(Option<String>),
}

impl Unattachable {
    fn text(&self, i18n: &I18n) -> String {
        match self {
            Self::Landing(notice) => notice.map_or_else(
                || i18n.t("archive_viewer.no_image"),
                |banner| banner.text(i18n),
            ),
            Self::Failed(code) => i18n.t(super::failure_key(code.as_deref().unwrap_or_default())),
        }
    }
}

/// The cited views of `link`'s register with their images, resolved by the
/// backend.
async fn attachable_views(
    api: &ApiClient,
    tree_id: Uuid,
    link: &ArchiveLink,
) -> Result<Attaching, Unattachable> {
    let target = api
        .archive_target(
            tree_id,
            link.source_id,
            link.citation_id,
            None,
            link.supplied.as_ref(),
        )
        .await
        .map_err(|error| Unattachable::Failed(error.code()))?;
    ArchiveRegister::of(tree_id, link, &target)
        .ok_or_else(|| Unattachable::Landing(Landing::of(link, Ok(target)).notice()))
}

/// Opens a portal address as it is: in an archive window on the desktop, in
/// a new tab on the web.
fn open_address(
    bridge: Option<&ArchiveViewerBridge>,
    address: &ArchiveAddress,
    i18n: &I18n,
    theme: &Theme,
) {
    match bridge {
        Some(bridge) => bridge.open_page(ArchivePageRequest {
            title: address.title.clone(),
            url: address.url.clone(),
            banner: None,
            messages: ArchiveViewerMessages::new(i18n, theme),
        }),
        None => ArchiveTab::open(&i18n.t("archive_viewer.searching")).load(&address.url),
    }
}

/// Adds the parts the reader completed, `written`, to the end of the
/// citation's `page`, at the reader's request (docs/archives.md §6.5). A
/// failure leaves the citation as it was, the register opened all the same.
async fn keep_parts(
    api: &ApiClient,
    tree_id: Uuid,
    citation_id: Uuid,
    page: Option<String>,
    written: String,
) {
    let page = match page.as_deref().map(str::trim) {
        Some(page) if !page.is_empty() => format!("{page}, {written}"),
        _ => written,
    };
    let body = CitationPatch {
        page: Patch::Set(page),
        ..CitationPatch::default()
    };
    if api
        .update_citation(tree_id, citation_id, &body)
        .await
        .is_err()
    {
        tracing::debug!("the completed parts of a citation were not saved");
    }
}

/// A browser tab opened during the reader's click, which the lookup then
/// sends to its page (`archive_tab.js`).
struct ArchiveTab {
    eval: Eval,
}

impl ArchiveTab {
    /// Opens the tab, showing `searching` until [`load`](Self::load).
    fn open(searching: &str) -> Self {
        Self {
            eval: crate::browser::script(
                include_str!("archive_tab.js"),
                &[("searching", serde_json::json!(searching))],
            ),
        }
    }

    fn load(self, url: &str) {
        // A tab the browser refused, or the reader closed, has nothing to
        // load; the script answers nothing either way.
        let _ = self.eval.send(url);
    }
}

#[cfg(test)]
mod tests {
    use std::any::Any;
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    use dioxus::core::{ElementId, Mutation, NoOpMutations};
    use dioxus::document::{Document, Eval, NoOpDocument};
    use dioxus_html::{PlatformEventData, SerializedHtmlEventConverter, SerializedMouseData};
    use oxidgene_archives::CitationEvidence;

    use super::*;
    use crate::i18n::Language;

    /// The virtual DOM a test drives, shared with the document below.
    type SharedDom = Rc<RefCell<Option<Rc<RefCell<VirtualDom>>>>>;

    /// A document whose scripts, like WebKit's `window.open`, run the page's
    /// pending work before they return: the virtual DOM renders in the
    /// middle of the script, as it does inside the click that opened the tab.
    struct RenderingDocument {
        dom: SharedDom,
        scripts: Rc<Cell<u32>>,
    }

    impl Document for RenderingDocument {
        fn eval(&self, js: String) -> Eval {
            self.scripts.set(self.scripts.get() + 1);
            let dom = self.dom.borrow().clone();
            if let Some(dom) = dom {
                dom.borrow_mut().render_immediate(&mut NoOpMutations);
            }
            NoOpDocument.eval(js)
        }
    }

    thread_local! {
        /// The panics of this thread, which Dioxus catches in a component and
        /// shows as an error, so that a test cannot see them otherwise.
        static PANICS: Cell<u32> = const { Cell::new(0) };
    }

    fn panics() -> u32 {
        PANICS.with(Cell::get)
    }

    fn count_panics() {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            PANICS.with(|count| count.set(count.get() + 1));
            previous(info);
        }));
    }

    fn host() -> Element {
        use_context_provider(|| Signal::new(Language::english()));
        use_context_provider(|| ApiClient::new("http://127.0.0.1:9"));
        let evidence = CitationEvidence {
            title: "AD37 - Exampleville - (aucun) - N - 1900 - 3E1/2 - vue 5d/13".to_owned(),
            ..CitationEvidence::default()
        };
        let offer = ArchiveOffer::of(Uuid::nil(), None, evidence).expect("a register");
        rsx! {
            ArchiveSourceLink {
                tree_id: Uuid::nil(),
                offer,
                text: "Register".to_owned(),
                event_id: Uuid::nil(),
                event_label: String::new(),
            }
        }
    }

    /// Opening a register's tab renders the component while the click is
    /// still running (WebKit runs the page's tasks inside `window.open`).
    /// Neither the callback running the click nor a handler it was called
    /// from may be borrowed then: Dioxus panics on replacing one that is,
    /// which stopped the application in Safari and the macOS window.
    #[tokio::test]
    async fn a_register_opens_though_the_page_renders_while_its_tab_opens() {
        dioxus_html::set_event_converter(Box::new(SerializedHtmlEventConverter));
        let scripts = Rc::new(Cell::new(0));
        count_panics();
        let slot: SharedDom = Rc::new(RefCell::new(None));
        let mut dom = VirtualDom::new(host);
        dom.insert_any_root_context(Box::new(Rc::new(RenderingDocument {
            dom: slot.clone(),
            scripts: scripts.clone(),
        }) as Rc<dyn Document>));
        let mutations = dom.rebuild_to_vec();
        let button = mutations
            .edits
            .iter()
            .find_map(|edit| match edit {
                Mutation::NewEventListener { name, id } if *name == "click" => Some(*id),
                _ => None,
            })
            .expect("a button listening to the click");
        let runtime = dom.runtime();
        *slot.borrow_mut() = Some(Rc::new(RefCell::new(dom)));

        let click: Rc<dyn Any> = Rc::new(PlatformEventData::new(Box::new(
            SerializedMouseData::default(),
        )));
        runtime.handle_event("click", Event::new(click, true), ElementId(button.0));

        assert_eq!(scripts.get(), 1, "the tab was opened by the click");
        assert_eq!(panics(), 0, "the page rendered while the tab opened");
    }
}
