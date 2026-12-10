//! Toolkit-independent stack for native page history.
use anilib_native::{api::models::AnimeSummary, catalog::CatalogRequest};
use anilib_native::media::downloads::DownloadRequest;

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum Section {
    Latest, Catalog, Lists, Stats, Moments, Clips, Downloads, Settings, Account,
}

impl Section {
    pub fn label(self) -> &'static str {
        match self {
            Self::Latest => "Новинки", Self::Catalog => "Каталог", Self::Lists => "Списки",
            Self::Stats => "Статистика", Self::Moments => "Моменты", Self::Clips => "Клипы",
            Self::Downloads => "Загрузки", Self::Settings => "Настройки", Self::Account => "Аккаунт",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Route {
    Feed { section: Section, page: u32, query: String },
    Catalog(CatalogRequest),
    Details(Box<AnimeSummary>),
    Watch { title: Box<AnimeSummary>, episode_id: i64, start: Option<u32> },
    Offline { id: String, request: Box<DownloadRequest> },
    Static(Section),
}

impl Route {
    pub fn section(section: Section) -> Self {
        match section {
            Section::Latest => Self::Feed { section, page: 1, query: String::new() },
            Section::Catalog => Self::Catalog(CatalogRequest::default()),
            _ => Self::Static(section),
        }
    }

    pub fn active(&self) -> Option<Section> {
        match self {
            Self::Feed { section, .. } | Self::Static(section) => Some(*section),
            Self::Catalog(_) => Some(Section::Catalog),
            Self::Details(_) | Self::Watch { .. } | Self::Offline { .. } => None,
        }
    }
}

pub struct History {
    routes: Vec<Route>,
    cursor: usize,
}

impl Default for History {
    fn default() -> Self {
        Self { routes: vec![Route::section(Section::Latest)], cursor: 0 }
    }
}

impl History {
    pub fn current(&self) -> &Route { &self.routes[self.cursor] }
    /// Record the ordering chosen by the backend on the current history entry.
    pub fn remember_catalog_seed(&mut self, seed: Option<&str>) {
        if let (Route::Catalog(request), Some(seed)) = (&mut self.routes[self.cursor], seed) {
            if request.seed.is_none() {
                request.seed = Some(seed.to_owned());
            }
        }
    }

    pub fn can_back(&self) -> bool { self.cursor > 0 }
    pub fn can_forward(&self) -> bool { self.cursor + 1 < self.routes.len() }

    pub fn push(&mut self, route: Route) -> bool {
        if *self.current() == route { return false; }
        self.routes.truncate(self.cursor + 1);
        self.routes.push(route);
        if self.routes.len() > 64 { self.routes.remove(0); }
        self.cursor = self.routes.len() - 1;
        true
    }

    pub fn back(&mut self) -> bool {
        if !self.can_back() { return false; }
        self.cursor -= 1;
        true
    }

    pub fn forward(&mut self) -> bool {
        if !self.can_forward() { return false; }
        self.cursor += 1;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_search_and_detail_across_back_and_forward() {
        let mut h = History::default();
        let request = CatalogRequest {
            page: 3,
            query: "аниме".into(),
            options: anilib_native::catalog::CatalogOptions {
                genres: vec![4], genres_exclude: vec![7], ..Default::default()
            },
            ..CatalogRequest::default()
        };
        let query = Route::Catalog(request.clone());
        assert!(h.push(query.clone()));
        assert!(!h.push(query));
        h.remember_catalog_seed(Some("known-order"));
        let query = Route::Catalog(CatalogRequest { seed: Some("known-order".into()), ..request });
        let detail = Route::Details(Box::new(AnimeSummary { id: 7, ..Default::default() }));
        h.push(detail.clone());
        assert!(h.back());
        assert_eq!(h.current(), &query);
        assert!(h.forward());
        assert_eq!(h.current(), &detail);
        assert!(!h.can_forward());
    }

    #[test]
    fn changing_branch_discards_forward_only_and_keeps_history_bounded() {
        let mut h = History::default();
        h.push(Route::section(Section::Settings));
        h.back();
        h.push(Route::section(Section::Account));
        assert!(!h.can_forward());
        h.back();
        assert_eq!(h.current().active(), Some(Section::Latest));
        for page in 1..99 {
            h.push(Route::Catalog(CatalogRequest { page, ..CatalogRequest::default() }));
        }
        assert_eq!(h.routes.len(), 64);
        assert!(!h.can_forward());
    }
}
