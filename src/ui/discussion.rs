//! Paginated AnimeLib discussion with safe text, vote counts and expandable replies.

use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    sync::Arc,
};

use anilib_native::api::models::{Comment, CommentsPage};
use futures_util::{StreamExt, stream};
use gpui::{Context, Div, FontWeight, RenderImage, div, img, prelude::*, px, rgb};
use html5ever::tokenizer::{
    BufferQueue, CharacterTokens, EndTag, TagToken, Token, TokenSink, TokenSinkResult, Tokenizer,
};

use super::{
    Palette, WindowState,
    chrome::{icon, text_button},
    posters,
};

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Subject {
    Title(i64),
    Episode(i64),
}

impl Subject {
    fn request(self) -> (i64, &'static str) {
        match self {
            Self::Title(id) => (id, "anime"),
            Self::Episode(id) => (id, "episodes"),
        }
    }
}

struct Message {
    data: Comment,
    text: String,
}

#[derive(Default)]
struct ThreadList {
    messages: Vec<Message>,
    replies: HashMap<i64, Vec<Message>>,
    expanded: HashSet<i64>,
    avatars: HashMap<i64, Arc<RenderImage>>,
    recent: bool,
    loading: bool,
    error: bool,
    page: u32,
    more: bool,
}

#[derive(Default)]
pub(super) struct Discussion {
    lists: HashMap<Subject, ThreadList>,
    pub(super) on_title: bool,
}

#[derive(Default)]
struct PlainText(RefCell<String>);

impl TokenSink for PlainText {
    type Handle = ();

    fn process_token(&self, token: Token, _: u64) -> TokenSinkResult<()> {
        let mut output = self.0.borrow_mut();
        match token {
            CharacterTokens(text) => output.push_str(&text),
            TagToken(tag)
                if tag.name.as_ref() == "br"
                    || (tag.kind == EndTag
                        && matches!(tag.name.as_ref(), "p" | "div" | "li" | "blockquote")) =>
            {
                output.push('\n')
            }
            _ => {}
        }
        TokenSinkResult::Continue
    }
}

pub(super) fn plain_text(html: &str) -> String {
    let input = BufferQueue::default();
    input.push_back(html.chars().take(32_768).collect::<String>().into());
    let tokenizer = Tokenizer::new(PlainText::default(), Default::default());
    let _ = tokenizer.feed(&input);
    tokenizer.end();
    tokenizer.sink.0.into_inner().trim().to_owned()
}

impl From<Comment> for Message {
    fn from(data: Comment) -> Self {
        Self {
            text: plain_text(&data.comment),
            data,
        }
    }
}

fn avatars(page: &CommentsPage) -> Vec<(i64, String)> {
    let mut seen = HashSet::new();
    page.root
        .iter()
        .chain(&page.replies)
        .filter_map(|comment| comment.user.as_ref())
        .filter_map(|user| Some((user.id, user.avatar.as_ref()?.url.clone())))
        .filter(|(id, url)| *id > 0 && !url.is_empty() && seen.insert(*id))
        .take(50)
        .collect()
}

impl WindowState {
    fn request_discussion(
        &mut self,
        subject: Subject,
        recent: bool,
        next: bool,
        cx: &mut Context<Self>,
    ) {
        let (id, post_type) = subject.request();
        if id <= 0 {
            return;
        }
        let list = self.discussion.lists.entry(subject).or_default();
        if list.loading {
            return;
        }
        if !next {
            *list = ThreadList {
                recent,
                ..Default::default()
            };
        }
        let page = list.page + 1;
        list.loading = true;
        list.error = false;
        let generation = self.generation;
        let api = self.api.clone();
        let task = self.runtime.spawn(async move {
            let result = api
                .comments(id, post_type, page, if recent { "new" } else { "best" })
                .await?;
            let images = avatars(&result);
            let roots = result
                .root
                .into_iter()
                .map(Message::from)
                .collect::<Vec<_>>();
            let replies = result
                .replies
                .into_iter()
                .map(Message::from)
                .collect::<Vec<_>>();
            Ok::<_, anilib_native::error::AppError>((roots, replies, result.has_next, images))
        });
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |state, cx| {
                if state.generation != generation {
                    return;
                }
                let Some(list) = state.discussion.lists.get_mut(&subject) else {
                    return;
                };
                list.loading = false;
                match result {
                    Ok(Ok((roots, replies, more, avatars))) => {
                        list.messages.extend(roots);
                        for reply in replies {
                            if let Some(parent) = reply.data.root_id.or(reply.data.parent_comment) {
                                list.replies.entry(parent).or_default().push(reply);
                            }
                        }
                        for replies in list.replies.values_mut() {
                            replies.sort_by(|left, right| {
                                left.data.created_at.cmp(&right.data.created_at)
                            });
                        }
                        list.more = more;
                        list.page = page;
                        state.load_discussion_avatars(subject, avatars, cx);
                    }
                    _ => list.error = true,
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn load_discussion_avatars(
        &self,
        subject: Subject,
        avatars: Vec<(i64, String)>,
        cx: &mut Context<Self>,
    ) {
        let Some(cache) = crate::public_cache_dir().map(|dir| dir.with_file_name("avatars-v1"))
        else {
            return;
        };
        let Ok(client) = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(8))
            .redirect(reqwest::redirect::Policy::none())
            .build()
        else {
            return;
        };
        let generation = self.generation;
        let (send, mut receive) = tokio::sync::mpsc::channel(8);
        self.runtime.spawn(async move {
            let mut images = stream::iter(avatars)
                .map(|(id, url)| {
                    let (cache, client) = (&cache, &client);
                    async move {
                        let (bytes, _) =
                            anilib_native::media::images::fetch_cached(cache, client, &url)
                                .await
                                .ok()?;
                        let image = tokio::task::spawn_blocking(move || {
                            let raw = posters::raster(&bytes)?;
                            Some(posters::render_image(raw.thumbnail(64, 64)))
                        })
                        .await
                        .ok()??;
                        Some((id, image))
                    }
                })
                .buffer_unordered(3);
            while let Some(image) = images.next().await {
                if let Some(image) = image
                    && send.send(image).await.is_err()
                {
                    break;
                }
            }
        });
        cx.spawn(async move |weak, cx| {
            let mut batch = Vec::with_capacity(8);
            while receive.recv_many(&mut batch, 8).await > 0 {
                if !weak
                    .update(cx, |state, cx| {
                        if state.generation != generation {
                            return false;
                        }
                        if let Some(list) = state.discussion.lists.get_mut(&subject) {
                            list.avatars.extend(batch.drain(..));
                            cx.notify();
                        }
                        true
                    })
                    .unwrap_or(false)
                {
                    break;
                }
            }
        })
        .detach();
    }

    pub(super) fn discussion_view(&self, subject: Subject, cx: &Context<Self>) -> Div {
        let p = self.palette();
        let panel = div()
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .rounded(px(14.0))
            .bg(rgb(p.panel))
            .border_1()
            .border_color(rgb(p.border));
        let Some(list) = self.discussion.lists.get(&subject) else {
            return panel.child(div().flex().child(
                text_button("open-discussion", "Показать комментарии", p).on_click(
                    cx.listener(move |s, _, _, cx| s.request_discussion(subject, false, false, cx)),
                ),
            ));
        };
        panel
            .child(div().flex().gap_2().items_center().children(
                [(false, "Лучшие"), (true, "Новые")].map(|(recent, label)| {
                    text_button(
                        if recent {
                            "discussion-new"
                        } else {
                            "discussion-best"
                        },
                        label,
                        p,
                    )
                    .when(recent == list.recent, |b| b.text_color(rgb(p.accent)))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.request_discussion(subject, recent, false, cx)
                    }))
                }),
            ))
            .children(list.messages.iter().map(|message| {
                let id = message.data.id;
                let replies = list.replies.get(&id).map_or(&[][..], Vec::as_slice);
                let expanded = list.expanded.contains(&id);
                div()
                    .id(("discussion-thread", id as usize))
                    .flex()
                    .flex_col()
                    .gap_2()
                    .py_2()
                    .child(comment(message, list, p))
                    .when(!replies.is_empty(), |group| {
                        group.child(
                            div().flex().pl(px(43.0)).child(
                                div()
                                    .id("toggle-replies")
                                    .cursor_pointer()
                                    .text_sm()
                                    .text_color(rgb(p.accent))
                                    .hover(|label| label.text_color(rgb(p.text)))
                                    .child(if expanded {
                                        "Скрыть ответы".into()
                                    } else {
                                        format!("Ответы · {}", replies.len())
                                    })
                                    .on_click(cx.listener(move |s, _, _, cx| {
                                        if let Some(list) = s.discussion.lists.get_mut(&subject) {
                                            if !list.expanded.remove(&id) {
                                                list.expanded.insert(id);
                                            }
                                            cx.notify();
                                        }
                                    })),
                            ),
                        )
                    })
                    .when(expanded, |group| {
                        group.children(
                            replies
                                .iter()
                                .map(|reply| div().pl(px(43.0)).child(comment(reply, list, p))),
                        )
                    })
            }))
            .when(list.loading, |panel| panel.child("Загружаем комментарии…"))
            .when(
                !list.loading && !list.error && list.messages.is_empty(),
                |panel| panel.child("Комментариев пока нет"),
            )
            .when(list.error, |panel| {
                panel.child("Не удалось загрузить комментарии.")
            })
            .when(!list.loading && (list.more || list.error), |panel| {
                let recent = list.recent;
                panel.child(
                    div().flex().child(
                        text_button(
                            "discussion-more",
                            if list.error {
                                "Повторить"
                            } else {
                                "Показать ещё"
                            },
                            p,
                        )
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.request_discussion(subject, recent, true, cx)
                        })),
                    ),
                )
            })
    }
}

fn comment(message: &Message, list: &ThreadList, p: Palette) -> Div {
    let user = message.data.user.as_ref();
    let name = user.map_or("Пользователь", |user| &user.username);
    let initial = name
        .chars()
        .next()
        .unwrap_or('П')
        .to_uppercase()
        .to_string();
    let shade = [0x6b7cff, 0xa36bff, 0x3ac6c9, 0x478c74][name
        .bytes()
        .fold(0usize, |a, b| a.wrapping_mul(31).wrapping_add(b as usize))
        % 4];
    let image = user.and_then(|user| list.avatars.get(&user.id));
    let avatar = div()
        .size(px(32.0))
        .flex_none()
        .rounded_full()
        .overflow_hidden()
        .flex()
        .items_center()
        .justify_center()
        .bg(rgb(shade))
        .text_color(rgb(0xffffff))
        .when_some(image, |avatar, image| {
            avatar.child(
                img(image.clone())
                    .size_full()
                    .rounded_full()
                    .object_fit(gpui::ObjectFit::Fill),
            )
        })
        .when(image.is_none(), |avatar| avatar.child(initial));
    div().flex().gap_3().child(avatar).child(
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(name.to_owned()),
                    )
                    .child(
                        div().text_xs().text_color(rgb(p.dim)).child(
                            message
                                .data
                                .created_at
                                .split('T')
                                .next()
                                .unwrap_or("")
                                .to_owned(),
                        ),
                    ),
            )
            .child(div().line_height(px(20.0)).child(message.text.clone()))
            .when_some(message.data.votes.as_ref(), |body, votes| {
                body.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .text_xs()
                        .text_color(rgb(p.muted))
                        .child(icon("thumbs-up", p.muted, 13.0))
                        .child(votes.up.to_string())
                        .child(div().w(px(7.0)))
                        .child(icon("thumbs-down", p.muted, 13.0))
                        .child(votes.down.to_string()),
                )
            }),
    )
}

#[cfg(test)]
#[test]
fn discussion_extracts_text_without_loading_html_resources() {
    assert_eq!(
        plain_text("<p>Да &amp; нет<br>Вторая строка</p><img src=x>"),
        "Да & нет\nВторая строка"
    );
}
