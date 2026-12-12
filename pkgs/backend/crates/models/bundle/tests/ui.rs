use std::collections::BTreeMap;

use bundle::BundleError;
use bundle::ui::{Binding, DataSource, Hydration, Screen, Section, SectionProps, Style, UiDoc};
use bundle::validate_ui;
use serde_json::json;

fn errors_for(ui: &UiDoc) -> Vec<BundleError> {
    let mut errs = Vec::new();
    validate_ui("petverse", ui, &mut errs);
    errs
}

fn home_ui() -> UiDoc {
    let mut screens = BTreeMap::new();
    screens.insert(
        "home".into(),
        Screen {
            id: "home".into(),
            route: "/".into(),
            title: "Trang chủ".into(),
            data: vec![],
            tokens: BTreeMap::new(),
            sections: vec![Section {
                id: "search".into(),
                component: "SearchHero".into(),
                hydration: Hydration::Load,
                props: SectionProps {
                    content: json!({
                        "placeholder": "Tìm thức ăn cho mèo...",
                        "submit_to": "/search",
                        "suggestions": []
                    }),
                    style: Style {
                        variant: Some("default".into()),
                        tokens: BTreeMap::new(),
                        ..Default::default()
                    },
                    layout: json!({}),
                },
                bindings: BTreeMap::new(),
                slots: BTreeMap::new(),
            }],
        },
    );
    UiDoc {
        version: 1,
        screens,
    }
}

#[test]
fn valid_home_passes() {
    assert!(errors_for(&home_ui()).is_empty());
}

#[test]
fn unknown_component_rejected() {
    let mut ui = home_ui();
    ui.screens.get_mut("home").unwrap().sections[0].component = "Nope".into();
    let errs = errors_for(&ui);
    assert!(errs.iter().any(|e| e.message.contains("unknown component")));
}

#[test]
fn depth_over_two_rejected() {
    let mut ui = home_ui();
    let leaf = Section {
        id: "leaf".into(),
        component: "EmptyState".into(),
        hydration: Hydration::None,
        props: SectionProps {
            content: json!({"title": "x"}),
            ..Default::default()
        },
        bindings: BTreeMap::new(),
        slots: BTreeMap::new(),
    };
    let mid = Section {
        id: "mid".into(),
        component: "EmptyState".into(),
        hydration: Hydration::None,
        props: SectionProps::default(),
        bindings: BTreeMap::new(),
        slots: BTreeMap::from([("s".into(), vec![leaf])]),
    };
    ui.screens.get_mut("home").unwrap().sections[0].slots =
        BTreeMap::from([("wrapper".into(), vec![mid])]);
    let errs = errors_for(&ui);
    assert!(
        errs.iter()
            .any(|e| e.message.contains("exceeds nesting depth"))
    );
}

#[test]
fn bad_token_and_binding_rejected() {
    let mut ui = home_ui();
    let sec = &mut ui.screens.get_mut("home").unwrap().sections[0];
    sec.props
        .style
        .tokens
        .insert("--lc-primary".into(), "red".into());
    sec.bindings.insert(
        "placeholder".into(),
        Binding {
            source: DataSource::Products,
            path: None,
        },
    );
    let errs = errors_for(&ui);
    assert!(errs.iter().any(|e| e.message.contains("is not allowed")));
    assert!(
        errs.iter()
            .any(|e| e.message.contains("not declared in screen.data"))
    );
}

#[test]
fn key_mismatch_and_bad_route_rejected() {
    let mut ui = home_ui();
    let scr = ui.screens.get_mut("home").unwrap();
    scr.id = "other".into();
    scr.route = "home".into();
    let errs = errors_for(&ui);
    assert!(
        errs.iter()
            .any(|e| e.message.contains("must equal screen.id"))
    );
    assert!(
        errs.iter()
            .any(|e| e.message.contains("must start with '/'"))
    );
}

#[test]
fn empty_screens_rejected() {
    let ui = UiDoc {
        version: 1,
        screens: BTreeMap::new(),
    };
    assert!(!errors_for(&ui).is_empty());
}
