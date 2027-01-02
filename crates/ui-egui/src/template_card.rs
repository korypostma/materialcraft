//! Home and New Graph share template tile faces and thumbnails.
use std::borrow::Cow;

use craft_behavior::keyed;
use craft_ui::contract::{ActivateOn, CollectionEvent, Props as _, SelectMode, ShowCollection as _, Sizing};
use craft_ui::list::ThumbAspect;
use craft_ui::primitives::ContentPainterCx;
use craft_ui::runtime::env::Env;
use craft_ui::style::{UiTokens, rgba_color};
use craft_ui::tile_grid::{CaptionType, ColumnRule, PictureEdge, TileGrid};
use egui::{Painter, Rect, Ui};
pub(crate) use materialcraft_engine::samples::Starter as TemplateCard;
use materialcraft_engine::samples::starter;

use crate::{i18n::tr, library, thumbs::Thumbs};

pub(crate) fn cards() -> impl IntoIterator<Item = &'static TemplateCard> {
    ["layered", "layered_direction", "layered_coat", "layered_scatter"].into_iter().filter_map(starter)
}

/// Dark leaves the canvas visible behind idle tiles, like the Library.
/// Return whether the picture sits on a filled card.
pub(crate) fn paint_backdrop(env: &Env, painter: &Painter, rect: Rect) -> bool {
    if crate::appearance::is_porcelain(env) {
        library::light_card(env, painter, rect);
        return true;
    }
    if crate::appearance::is_graphite(env) && crate::appearance::graphite::brightness(env) == crate::theme::Brightness::Dark {
        return false;
    }
    let tokens = &env.tokens;
    painter.rect_filled(rect, UiTokens::corner(tokens.shape.radius.control), library::template_fill(&tokens.color));
    true
}

/// Separate pale materials from light cards without darkening their captions.
pub(crate) fn paint_preview(thumbs: &Thumbs, cx: &ContentPainterCx, rect: Rect, id: &str) -> bool {
    let style = cx.style_cx();
    let preview = if style.mode() == craft_theme::Mode::Light && crate::appearance::is_graphite_style(&style) {
        let tokens = style.tokens;
        cx.painter.rect_filled(rect, UiTokens::corner(tokens.shape.radius.control), rgba_color(tokens.color.text.muted));
        rect.shrink(tokens.space.pad.control)
    } else {
        rect
    };
    thumbs.paint_template(cx, preview, id)
}

pub(crate) fn show(ui: &mut Ui, thumbs: &Thumbs) -> Option<String> {
    let cards: Vec<_> = cards().into_iter().collect();
    let source = keyed(&cards, |card| card.id).with_text(|card| Cow::Borrowed(tr(card.label)));
    let env = Env::of(ui);
    let painter = ui.painter().clone();
    let porcelain = crate::appearance::is_porcelain(&env);

    // Keep four starters in one row until their captions would be narrower than Library tiles
    let columns = if ui.available_width() < cards.len() as f32 * library::large_tile(ui).x { 2 } else { cards.len() };
    let grid = TileGrid::new(tr("Templates"))
        .select(SelectMode::Single)
        .activate(ActivateOn::Click)
        .column_rule(ColumnRule::Exactly(columns))
        .picture_edge(PictureEdge::Fill)
        .caption_type(CaptionType::Body)
        .detail_line()
        .sizing(Sizing::FillWidth)
        .natural_height(true);
    let tiles = |ui: &mut Ui| {
        grid.show_items(ui, &source, &mut |_, item| {
            let Some(&card) = cards.get(item.at) else { return library::asset_tile(String::new()) };
            paint_backdrop(&env, &painter, item.rect);
            if porcelain && item.row.hovered && !item.row.selected {
                library::light_card_hover(&env, &painter, item.rect);
            }
            library::asset_tile(tr(card.label).to_owned()).detail(tr(card.section)).description(tr(card.description)).tooltip(tr(card.description)).thumb(
                ThumbAspect::SQUARE,
                move |cx, rect| {
                    paint_preview(thumbs, cx, rect, card.id);
                },
            )
        })
    };
    let result = library::asset_feedback(ui, |ui| crate::sidebar::with_tree_selection(ui, &env, tiles));
    crate::toolbar::collection_cursor(&result.response);
    result.response.events.into_iter().find_map(|event| match event {
        CollectionEvent::Activate(id) => Some(id.to_owned()),
        _ => None,
    })
}
