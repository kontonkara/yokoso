//! The tray: an icon for each item that isn't passive (unless configured) or
//! hidden, in the order they came. With `drawer = true`, unpinned items sit
//! behind a toggle button until opened. A click activates an item (or opens
//! its menu, where it has only that), the middle button its second action,
//! the right one its menu, the wheel scrolls it.

use yokoso_ui::el::{Align, Edges, El, Ink, Size};

use super::Msg;
use crate::{config::Tray, sni::Item};

/// What of the tray shows, the words on resting aside: an app that says
/// something new in its tooltip every second or two draws nothing.
pub fn looks(items: &[Item]) -> Vec<Item> {
    items
        .iter()
        .map(|item| Item {
            tooltip: String::new(),
            ..item.clone()
        })
        .collect()
}

/// The visible tray items after applying `passive` and `hidden`.
pub fn visible<'a>(items: &'a [Item], config: &Tray) -> Vec<&'a Item> {
    items
        .iter()
        .filter(|item| (config.passive || item.status != "Passive") && !config.hidden.iter().any(|id| id == &item.id))
        .collect()
}

fn button(item: &Item, icon: f32, open: Option<&str>, vertical: bool) -> El<Msg> {
    let address = item.address.clone();
    let picture = match &item.icon {
        Some(picture) => El::picture(picture.clone()),
        // An item without an icon still has a place to click.
        None => El::icon("bell"),
    };
    let on_press = if item.only_menu {
        Msg::TrayMenu(address.clone())
    } else {
        Msg::TrayActivate(address.clone())
    };
    let about = [&item.tooltip, &item.title, &item.id]
        .into_iter()
        .find(|text| !text.is_empty())
        .cloned()
        .unwrap_or_default();
    let pic = picture.width(Size::Fixed(icon)).height(Size::Fixed(icon));
    let children = if vertical {
        vec![El::column(0.0, vec![pic]).align(Align::Center).width(Size::Fill(1.0))]
    } else {
        vec![pic]
    };
    let btn = El::press(0.0, children, Some(on_press))
        .selected(open.and_then(|part| part.strip_prefix("tray:")) == Some(item.address.as_str()))
        .on_middle(Msg::TraySecondary(address.clone()))
        .on_secondary(Msg::TrayMenu(address.clone()))
        .on_scroll(move |steps| Msg::TrayScroll(address.clone(), steps))
        .key(("tray", item.address.as_str()))
        .padding(Edges::all(6.0));
    let btn = if vertical {
        btn.width(Size::Fill(1.0))
    } else {
        btn.height(Size::Fill(1.0))
    };
    btn.tooltip(about)
}

/// The part; None with nothing visible in the tray.
pub fn view(
    items: &[Item],
    config: &Tray,
    drawer_open: bool,
    icon: f32,
    open: Option<&str>,
    vertical: bool,
) -> Option<El<Msg>> {
    let kept = visible(items, config);
    if kept.is_empty() {
        return None;
    }
    let mut shown: Vec<El<Msg>> = Vec::new();
    if config.drawer {
        let mut drawn = Vec::new();
        let mut pinned = Vec::new();
        for item in kept {
            if config.pinned.iter().any(|id| id == &item.id) {
                pinned.push(item);
            } else {
                drawn.push(item);
            }
        }
        if !drawn.is_empty() {
            let chevron = match (vertical, drawer_open) {
                (false, true) => "chevron-right",
                (false, false) => "chevron-left",
                (true, true) => "chevron-down",
                (true, false) => "chevron-up",
            };
            let arrow = El::icon(chevron).ink(Ink::OnSurfaceVariant);
            let toggle = El::press(
                0.0,
                if vertical {
                    vec![El::column(0.0, vec![arrow]).align(Align::Center).width(Size::Fill(1.0))]
                } else {
                    vec![arrow]
                },
                Some(Msg::TrayDrawer),
            )
            .selected(drawer_open)
            .key("tray:drawer")
            .padding(Edges::all(6.0));
            let toggle = if vertical {
                toggle.width(Size::Fill(1.0))
            } else {
                toggle.height(Size::Fill(1.0))
            };
            shown.push(toggle.tooltip(if drawer_open { "Hide tray" } else { "Show tray" }));
            if drawer_open {
                for item in drawn {
                    shown.push(button(item, icon, open, vertical).glide().roams());
                }
            }
        }
        for item in pinned {
            shown.push(button(item, icon, open, vertical));
        }
    } else {
        for item in kept {
            shown.push(button(item, icon, open, vertical));
        }
    }
    (!shown.is_empty()).then(|| {
        if vertical {
            El::column(2.0, shown)
                .align(Align::Center)
                .width(Size::Fill(1.0))
                .key("tray")
        } else {
            El::row(2.0, shown).height(Size::Fill(1.0)).key("tray")
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &str, status: &str) -> Item {
        Item {
            address: format!(":{id}"),
            id: id.into(),
            title: id.into(),
            tooltip: String::new(),
            status: status.into(),
            only_menu: false,
            menu: None,
            icon: None,
        }
    }

    #[test]
    fn hidden_and_passive_items_follow_config() {
        let items = [item("a", "Active"), item("b", "Passive"), item("c", "Active")];
        let mut cfg = Tray::default();
        assert_eq!(visible(&items, &cfg).len(), 2);
        cfg.passive = true;
        assert_eq!(visible(&items, &cfg).len(), 3);
        cfg.hidden = vec!["c".into()];
        let ids: Vec<&str> = visible(&items, &cfg).into_iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, ["a", "b"]);
    }
}
