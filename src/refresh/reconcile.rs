use crate::{
    cache::RootStamp,
    changes::{ChangeBatch, Coverage, RescanReason},
};
use std::path::{Component, PathBuf};
#[derive(Debug, PartialEq, Eq)]
pub enum ReconcilePlan {
    Unchanged,
    Patch { paths: Vec<PathBuf> },
    FullScan(RescanReason),
}
pub fn plan_changes(batch: &ChangeBatch, _root: &RootStamp, has_hardlinks: bool) -> ReconcilePlan {
    if let Coverage::FullScanRequired(reason) = batch.coverage {
        return ReconcilePlan::FullScan(reason);
    }
    if batch.outside_hardlink && has_hardlinks {
        return ReconcilePlan::FullScan(RescanReason::Hardlinks);
    }
    let mut paths = vec![];
    for (path, recursive) in batch
        .dirty_paths
        .iter()
        .map(|p| (p, false))
        .chain(batch.recursive_paths.iter().map(|p| (p, true)))
    {
        if path
            .components()
            .any(|c| !matches!(c, Component::Normal(_) | Component::CurDir))
        {
            return ReconcilePlan::FullScan(RescanReason::HistoryLost);
        }
        let normalized: PathBuf = path
            .components()
            .filter_map(|c| {
                if let Component::Normal(n) = c {
                    Some(n)
                } else {
                    None
                }
            })
            .collect();
        paths.push(if recursive {
            normalized
        } else {
            normalized
                .parent()
                .unwrap_or(std::path::Path::new(""))
                .to_owned()
        });
    }
    paths.sort();
    paths.dedup();
    let mut minimal: Vec<PathBuf> = vec![];
    for path in paths {
        if !minimal.iter().any(|p| path.starts_with(p)) {
            minimal.push(path)
        }
    }
    if minimal.is_empty() {
        ReconcilePlan::Unchanged
    } else {
        ReconcilePlan::Patch { paths: minimal }
    }
}
