//! Native title detail: substantive public API metadata, without requesting media playback.

use std::collections::BTreeMap;

use anilib_native::{api::models::Episode, catalog};
use gpui::{AnyElement, Context, Div, FontWeight, Window, div, linear_color_stop, linear_gradient, prelude::*, px, rgb};

use super::{Content, Palette, WindowState, chrome::{icon, text_button}};

const EPISODE_RENDER_LIMIT: usize = 400;

/// Group episodes by season; preserve feed order within each season, including specials.
fn episode_sections(rows: &[Episode]) -> Vec<(&str, Vec<&Episode>)> {
    let mut sections = BTreeMap::<&str, Vec<&Episode>>::new();
    for row in rows.iter().take(EPISODE_RENDER_LIMIT) {
        sections.entry(row.season.trim()).or_default().push(row);
    }
    let mut sections: Vec<_> = sections.into_iter().collect();
    sections.sort_by(|(left, _), (right, _)| {
        match (left.parse::<u32>(), right.parse::<u32>()) {
            (Ok(left), Ok(right)) => left.cmp(&right),
            (Ok(_), Err(_)) => std::cmp::Ordering::Less,
            (Err(_), Ok(_)) => std::cmp::Ordering::Greater,
            (Err(_), Err(_)) => left.cmp(right),
        }
    });
    sections
}

/// Return clean, optional metadata for a label or chip.
fn label(raw: &str) -> Option<&str> {
    let s = raw.trim();
    (!s.is_empty()).then_some(s)
}

fn panel(p: Palette) -> Div {
    div().min_w_0().flex().flex_col().gap_3().rounded(px(14.0)).p_4()
        .bg(rgb(p.panel)).border_1().border_color(rgb(p.border))
}

fn chip(icon_name: &'static str, text: String, p: Palette) -> Div {
    div().flex().items_center().gap_1().rounded_full().py_1().px_2()
        .bg(rgb(p.control)).border_1().border_color(rgb(p.border))
        .child(icon(icon_name, p.accent, 14.0))
        .child(div().min_w_0().text_xs().child(text))
}

fn section_label(glyph: &'static str, caption: String, p: Palette) -> Div {
    div().flex().items_center().gap_2()
        .child(icon(glyph, p.accent, 17.0))
        .child(div().font_weight(FontWeight::SEMIBOLD).child(caption))
}

impl WindowState {
    /// Render title details from the loaded route; stack metadata on compact windows.
    ///
    /// `window` supplies the current viewport and `cx` binds navigation on the Back button.
    pub(super) fn title_page(&self, window: &Window, cx: &Context<Self>) -> AnyElement {
        let p = self.palette();
        let back = text_button("details-back", "← Назад", p)
            .on_click(cx.listener(|s, _, w, cx| s.history_go(false, w, cx)))
            .on_key_down(cx.listener(|s, event: &gpui::KeyDownEvent, w, cx| {
                if !event.is_held && matches!(event.keystroke.key.as_str(), "enter" | "space") {
                    cx.stop_propagation();
                    s.history_go(false, w, cx);
                }
            }));
        let root = div().flex().flex_col().gap_4().child(div().child(back));
        let Content::Title(title) = &self.content else {
            return root.child(self.message_for_content(cx)).into_any_element();
        };
        let data = &title.detail;
        let base = &data.base;
        let name = catalog::localized(base);
        let compact = f32::from(window.viewport_size().width) < 990.0;
        let score = base.rating.as_ref().and_then(|value|
            label(&value.average_formated).or_else(|| label(&value.average)))
            .filter(|value| value.replace(',', ".").parse::<f32>().is_ok_and(|n| n > 0.0 && n <= 10.0));
        let attributes = [
            ("layers", base.kind.as_ref().and_then(|v| label(&v.label))),
            ("calendar", base.release_date_string.as_deref().and_then(label)),
            ("status", base.status.as_ref().and_then(|v| label(&v.label))),
            ("star", score),
        ];
        let hero = panel(p).min_h(px(170.0)).justify_end().p_5()
            .bg(linear_gradient(118.0, linear_color_stop(rgb(p.hero_start), 0.0),
                linear_color_stop(rgb(p.hero_end), 1.0)))
            .child(div().text_xs().text_color(rgb(p.accent)).child("АНИМЕ · КАРТОЧКА ТАЙТЛА"))
            .child(div().text_size(px(if compact { 23.0 } else { 32.0 }))
                .font_weight(FontWeight::BOLD).child(name.to_owned()))
            .when_some(label(&base.name).filter(|original| *original != name), |this, original|
                this.child(div().text_sm().text_color(rgb(p.muted)).child(original.to_owned())))
            .child(div().flex().flex_wrap().gap_2()
                .children(attributes.into_iter().filter_map(|(glyph, text)| text.map(|text| chip(glyph, text.to_owned(), p)))));
        let synopsis = panel(p).flex_1()
            .child(section_label("lists", "Описание".into(), p))
            .child(div().text_sm().line_height(px(22.0)).text_color(rgb(p.muted))
                .child(label(&data.description).unwrap_or("Описание отсутствует.").to_owned()));
        let genres = data.genres.iter().filter_map(|v| label(&v.name)).take(32).collect::<Vec<_>>();
        let studios = data.publisher.iter().filter_map(|v|
            v.rus_name.as_deref().and_then(label).or_else(|| label(&v.name)))
            .take(8).collect::<Vec<_>>();
        let facts = panel(p).when(!compact, |this| this.w(px(272.0)).flex_none())
            .child(section_label("tags", "Жанры и студии".into(), p))
            .when(genres.is_empty(), |this| this.child(div().text_sm().text_color(rgb(p.muted)).child("Жанры не указаны.")))
            .child(div().flex().flex_wrap().gap_1().children(genres.into_iter().map(|name| chip("tags", name.into(), p))))
            .when(!studios.is_empty(), |this| this.child(div().text_sm().text_color(rgb(p.muted))
                .child(format!("Студии: {}", studios.join(", ")))));
        let meta = div().flex().gap_3().when(compact, |this| this.flex_col()).child(synopsis).child(facts);

        let caption = title.episodes.as_ref().map_or_else(|_| "Эпизоды".to_owned(), |rows| format!("Эпизоды · {}", rows.len()));
        let mut episodes = panel(p).child(section_label("layers", caption, p));
        match &title.episodes {
            Err(_) => { episodes = episodes.child(div().text_sm().text_color(rgb(p.muted)).child("Не удалось загрузить эпизоды.")); }
            Ok(rows) if rows.is_empty() => { episodes = episodes.child(div().text_sm().text_color(rgb(p.muted)).child("Пока нет доступных эпизодов.")); }
            Ok(rows) => {
                let count = rows.len();
                for (season, entries) in episode_sections(rows) {
                    let heading = if season.is_empty() { "Без номера сезона".into() } else { format!("Сезон {season}") };
                    episodes = episodes.child(div().text_sm().font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(p.accent)).child(heading));
                    for episode in entries {
                        let number = label(&episode.number).unwrap_or("—");
                        let row = div().min_w_0().flex().items_center().gap_3().px_3().py_2()
                            .rounded_md().bg(rgb(p.control))
                            .child(div().flex_none().text_sm().text_color(rgb(p.accent)).child(format!("Серия {number}")))
                            .when_some(label(&episode.name), |row, title|
                                row.child(div().min_w_0().truncate().text_sm().child(title.to_owned())));
                        episodes = episodes.child(row);
                    }
                }
                if count > EPISODE_RENDER_LIMIT {
                    episodes = episodes.child(div().text_sm().text_color(rgb(p.muted))
                        .child(format!("Показано {EPISODE_RENDER_LIMIT} из {count}.")));
                }
            }
        }
        root.child(hero).child(meta).child(episodes).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_episodes_without_renumbering_specials_or_reordering_feed() {
        let rows = [
            Episode { season: " 2 ".into(), number: "12.5".into(), ..Episode::default() },
            Episode { season: "1".into(), number: "2".into(), ..Episode::default() },
            Episode { season: "2".into(), number: "12".into(), ..Episode::default() },
            Episode { number: "OVA".into(), ..Episode::default() },
            Episode { season: "10".into(), number: "1".into(), ..Episode::default() },
        ];
        let sections = episode_sections(&rows);
        assert_eq!(sections.iter().map(|(name, _)| *name).collect::<Vec<_>>(), ["1", "2", "10", ""]);
        assert_eq!(sections[1].1.iter().map(|entry| entry.number.as_str()).collect::<Vec<_>>(), ["12.5", "12"]);
        assert_eq!(sections[3].1[0].number, "OVA");
        assert_eq!(label("  "), None);
    }

    #[test]
    fn bounds_the_amount_of_content_rendered_from_wire() {
        let rows = vec![Episode::default(); EPISODE_RENDER_LIMIT + 1];
        assert_eq!(episode_sections(&rows)[0].1.len(), EPISODE_RENDER_LIMIT);
    }
}
