use crate::domain::Tier;

pub fn route(prompt: &str) -> Tier {
    let text = prompt.to_lowercase();
    if [
        "implement",
        "refactor",
        "debug",
        "investig",
        "arquitet",
        "architecture",
        "feature",
        "endpoint",
        "bug",
        "implementa",
        "corrigir",
    ]
    .iter()
    .any(|word| text.contains(word))
    {
        return Tier::Deep;
    }
    if [
        "checkbox",
        "summary",
        "summarize",
        "resumo",
        "format",
        "checklist",
        "status",
        "compact memory",
        "documentation",
    ]
    .iter()
    .any(|word| text.contains(word))
    {
        Tier::Fast
    } else {
        Tier::Deep
    }
}
