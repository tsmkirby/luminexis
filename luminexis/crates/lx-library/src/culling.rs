use super::*;
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum Flag {
    #[default]
    None = 0,
    Pick = 1,
    Reject = 2,
}
impl Flag {
    pub(crate) fn from_db(n: u8) -> Self {
        match n {
            1 => Self::Pick,
            2 => Self::Reject,
            _ => Self::None,
        }
    }
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Decision {
    pub rating: u8,
    pub flag: Flag,
    pub label: Option<String>,
}
#[derive(Clone, Copy, Debug, Default)]
pub enum Sort {
    #[default]
    Capture,
    Newest,
    Path,
    Rating,
}
#[derive(Clone, Debug, Default)]
pub struct Filter {
    pub min_rating: Option<u8>,
    pub max_rating: Option<u8>,
    pub flag: Option<Flag>,
    pub label: Option<String>,
    pub camera: Option<String>,
    pub lens: Option<String>,
    pub path_contains: Option<String>,
    pub from_us: Option<i64>,
    pub until_us: Option<i64>,
    pub collapse_bursts: bool,
    pub sort: Sort,
}
impl Catalogue {
    pub fn query(&self, f: &Filter) -> Result<Vec<PhotoId>> {
        let mut sql = String::from("SELECT id FROM photos WHERE present=1");
        let mut values: Vec<rusqlite::types::Value> = Vec::new();
        macro_rules! condition {
            ($field:expr,$value:expr) => {
                if let Some(v) = $value {
                    sql.push_str(concat!(" AND ", $field, "?"));
                    values.push(v.into());
                }
            };
        }
        condition!("rating >= ", f.min_rating.map(i64::from));
        condition!("rating <= ", f.max_rating.map(i64::from));
        condition!("flag = ", f.flag.map(|v| v as i64));
        condition!("label = ", f.label.clone());
        condition!("camera = ", f.camera.clone());
        condition!("lens = ", f.lens.clone());
        if let Some(text) = &f.path_contains {
            sql.push_str(" AND instr(lower(path), lower(?)) > 0");
            values.push(text.clone().into());
        }
        condition!("capture_us >= ", f.from_us);
        condition!("capture_us < ", f.until_us);
        if f.collapse_bursts {
            sql.push_str(" GROUP BY COALESCE(burst,id)");
            sql = sql.replacen("SELECT id", "SELECT MIN(id)", 1);
        }
        sql.push_str(match f.sort {
            Sort::Capture => " ORDER BY capture_us IS NULL,capture_us,id",
            Sort::Newest => " ORDER BY capture_us IS NULL,capture_us DESC,id",
            Sort::Path => " ORDER BY path,id",
            Sort::Rating => " ORDER BY rating DESC,capture_us,id",
        });
        let mut s = self.db.prepare(&sql)?;
        Ok(
            s.query_map(rusqlite::params_from_iter(values), |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?,
        )
    }
    pub fn decision(&self, id: PhotoId) -> Result<Decision> {
        Ok(self.db.query_row(
            "SELECT rating,flag,label FROM photos WHERE id=?",
            [id],
            |r| {
                Ok(Decision {
                    rating: r.get(0)?,
                    flag: Flag::from_db(r.get(1)?),
                    label: r.get(2)?,
                })
            },
        )?)
    }
    pub fn set_decision(&self, id: PhotoId, d: &Decision) -> Result<()> {
        if self.db.execute(
            "UPDATE photos SET rating=?,flag=?,label=? WHERE id=?",
            params![d.rating, d.flag as u8, d.label, id],
        )? != 1
        {
            return Err("Unknown photo".into());
        }
        Ok(())
    }
}
#[derive(Clone, Debug)]
pub enum CullCommand {
    Rate(u8),
    Flag(Flag),
    Label(Option<String>),
    Next,
    Previous,
    NextUnrated,
    Undo,
    Redo,
}
#[derive(Default)]
pub struct Culler {
    pub selected: Option<PhotoId>,
    pub filter: Filter,
    undo: Vec<Vec<(PhotoId, Decision, Decision)>>,
    redo: Vec<Vec<(PhotoId, Decision, Decision)>>,
    order: Vec<PhotoId>,
    unrated: Vec<usize>,
    last_changed: Vec<PhotoId>,
}
impl Culler {
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Photo whose persisted decision changed in the most recent command.
    pub fn last_changed(&self) -> Option<PhotoId> {
        self.last_changed.first().copied()
    }
    pub fn changed_ids(&self) -> &[PhotoId] {
        &self.last_changed
    }
    pub fn discard_missing(&mut self, present: impl Fn(PhotoId) -> bool) {
        for history in [&mut self.undo, &mut self.redo] {
            for batch in history.iter_mut() {
                batch.retain(|(id, _, _)| present(*id));
            }
            history.retain(|batch| !batch.is_empty());
        }
    }
    pub fn execute_batch(
        &mut self,
        c: &Catalogue,
        ids: &[PhotoId],
        command: &CullCommand,
    ) -> Result<()> {
        self.last_changed.clear();
        // Take the writer slot before reading the decisions. A thumbnail
        // writer can otherwise invalidate the WAL snapshot before our update.
        let tx = rusqlite::Transaction::new_unchecked(
            &c.db,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        let mut changes = Vec::new();
        for id in ids {
            let before = c.decision(*id)?;
            let mut after = before.clone();
            match command {
                CullCommand::Rate(n) => after.rating = *n,
                CullCommand::Flag(f) => after.flag = *f,
                CullCommand::Label(l) => after.label = l.clone(),
                _ => return Err("Expected a decision command".into()),
            }
            if after != before {
                c.set_decision(*id, &after)?;
                changes.push((*id, before, after));
            }
        }
        tx.commit()?;
        if !changes.is_empty() {
            self.last_changed
                .extend(changes.iter().map(|(id, _, _)| *id));
            self.undo.push(changes);
            self.redo.clear();
        }
        Ok(())
    }
    pub fn refresh(&mut self, c: &Catalogue) -> Result<()> {
        let order = c.query(&self.filter)?;
        let mut statement =
            c.db.prepare_cached("SELECT id FROM photos WHERE present=1 AND rating=0")?;
        let unrated: std::collections::HashSet<PhotoId> = statement
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        let unrated = order
            .iter()
            .enumerate()
            .filter_map(|(i, id)| unrated.contains(id).then_some(i))
            .collect();
        self.replace_order(order, unrated);
        Ok(())
    }
    pub fn replace_order(&mut self, order: Vec<PhotoId>, unrated: Vec<usize>) {
        let old_pos = self
            .selected
            .and_then(|id| self.order.iter().position(|p| *p == id))
            .unwrap_or(0);
        self.order = order;
        self.unrated = unrated;
        if !self.selected.is_some_and(|id| self.order.contains(&id)) {
            self.selected = self
                .order
                .get(old_pos.min(self.order.len().saturating_sub(1)))
                .copied();
        }
    }
    pub fn execute(&mut self, c: &Catalogue, command: CullCommand) -> Result<Option<PhotoId>> {
        self.execute_indexed(c, command, true)
    }
    pub fn execute_indexed(
        &mut self,
        c: &Catalogue,
        command: CullCommand,
        refresh: bool,
    ) -> Result<Option<PhotoId>> {
        self.last_changed.clear();
        match command {
            CullCommand::Undo | CullCommand::Redo => {
                let (from, to) = if matches!(command, CullCommand::Undo) {
                    (&mut self.undo, &mut self.redo)
                } else {
                    (&mut self.redo, &mut self.undo)
                };
                if let Some(batch) = from.last() {
                    let tx = c.db.unchecked_transaction()?;
                    for (id, before, after) in batch {
                        c.set_decision(
                            *id,
                            if matches!(command, CullCommand::Undo) {
                                before
                            } else {
                                after
                            },
                        )?;
                    }
                    tx.commit()?;
                    self.selected = batch.first().map(|(id, _, _)| *id);
                    self.last_changed.extend(batch.iter().map(|(id, _, _)| *id));
                    to.push(from.pop().unwrap());
                }
                if refresh {
                    self.refresh(c)?;
                }
            }
            CullCommand::Next | CullCommand::Previous | CullCommand::NextUnrated => {
                let pos = self
                    .selected
                    .and_then(|id| self.order.iter().position(|p| *p == id));
                let candidate = if matches!(command, CullCommand::Previous) {
                    pos.and_then(|p| p.checked_sub(1))
                        .and_then(|p| self.order.get(p))
                        .copied()
                } else {
                    let tail = &self.order[pos.map_or(0, |p| p + 1)..];
                    if matches!(command, CullCommand::NextUnrated) {
                        let start = pos.map_or(0, |p| p + 1);
                        let index = self.unrated.partition_point(|i| *i < start);
                        self.unrated.get(index).map(|i| self.order[*i])
                    } else {
                        tail.first().copied()
                    }
                };
                if candidate.is_some() {
                    self.selected = candidate;
                }
            }
            _ => {
                if let Some(id) = self.selected {
                    self.execute_batch(c, &[id], &command)?;
                    if refresh && !self.last_changed.is_empty() {
                        self.refresh(c)?;
                    }
                }
            }
        }
        Ok(self.selected)
    }
}
