use crate::components::check_list::CheckList;
use crate::components::ico::{Ico, Icon};
use crate::kit::format::country_name;
use airoute_contract::{CheckItem, Status};
use leptos::prelude::*;

/// Итог проверки на последнем шаге: раскрыт сам, только если есть замечания.
#[component]
pub fn SetupChecks(checks: Vec<CheckItem>) -> impl IntoView {
    let failed = checks.iter().any(|c| c.status == Status::Fail);
    let problem = checks.iter().any(|c| c.status != Status::Ok);
    let country = checks.iter().find(|c| c.id == "country" && c.status == Status::Ok).map(|c| c.text.chars().take(2).collect::<String>());
    let title = match (failed, problem, country.filter(|c| !c.is_empty())) {
        (true, ..) => "Проверка нашла проблему".to_string(),
        (_, true, _) => "Работает, но есть замечания".to_string(),
        (.., Some(country)) => format!("Проверка пройдена, страна: {}", country_name(&country)),
        _ => "Проверка пройдена".to_string(),
    };
    let tone = if failed {
        "bad"
    } else if problem {
        "warn"
    } else {
        "good"
    };
    view! {
        <details class="panel setup-checks" open=problem>
            <summary>
                <Ico icon=if problem { Icon::ALERT } else { Icon::CHECK } class=tone />
                {title}
                <span class="more">"Подробнее"</span>
            </summary>
            <CheckList items=Signal::stored(checks) />
        </details>
    }
}
