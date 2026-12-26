//! OpenCode picker and offline cache priority, independent of the service.
use super::service_catalog::{Adapter, Candidates, Options, Selection};
use super::{ApiVersion, Provider};
use std::collections::{HashMap, HashSet};

pub(crate) const CATALOG: Adapter = Adapter {
    provider: Provider::OPENCODE,
    // Catalog 1.3 adds a projection of a preselected service snapshot.
    required: ApiVersion::V1_3,
    list,
    project: select,
};

/// Preserve service order and the first occurrence of each eligible ID.
/// A selected model outside the listing displaces the last row if needed.
fn list(input: Candidates<'_>) -> Options {
    let mut seen = HashSet::new();
    let mut rows = Vec::new();
    let mut truncated = false;
    for row in input.rows {
        let Some(id) = row["value"].as_str() else {
            continue;
        };
        if !seen.insert(id.to_owned()) {
            continue;
        }
        if rows.len() == input.limit {
            truncated = true;
            break;
        }
        rows.push(row);
    }
    if let Some(selected) = input.selected {
        // The extra row that established truncation was never admitted.
        if !rows.iter().any(|row| row["value"] == selected["value"]) {
            if rows.len() == input.limit {
                rows.pop();
                truncated = true;
            }
            if input.limit > 0 {
                rows.push(selected);
            }
        }
    }
    Options { rows, truncated }
}

// Default, current and pending session choices, favorites in saved order,
// configured and free models in service order. Keep the first occurrence.
fn select(input: Selection<'_>) -> Options {
    let Selection {
        models,
        default,
        pinned,
        favorites,
        configured,
        limit,
    } = input;
    let by_value: HashMap<_, _> = models.iter().filter_map(|m| Some((m.id()?, m))).collect();
    let candidates = by_value
        .get(default)
        .copied()
        .into_iter()
        .chain(pinned.iter().filter_map(|p| by_value.get(p).copied()))
        .chain(
            favorites
                .iter()
                .filter_map(|f| by_value.get(f.as_str()).copied()),
        )
        .chain(
            models
                .iter()
                .filter(|m| m.provider().is_some_and(|p| configured.contains(p))),
        )
        .chain(models.iter().filter(|m| m.free()));
    let mut seen = HashSet::new();
    let mut rows = Vec::new();
    for model in candidates {
        let Some(id) = model.id() else { continue };
        if !seen.insert(id) {
            continue;
        }
        if rows.len() == limit {
            return Options {
                rows,
                truncated: true,
            };
        }
        rows.push(model.marked(favorites.iter().any(|f| f == id), id == default));
    }
    Options {
        rows,
        truncated: false,
    }
}
