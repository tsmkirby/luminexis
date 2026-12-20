use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedFilter {
    pub query: String,
    pub sort: String,
    pub view: Option<String>,
    pub decision: u8,
}
impl SavedFilter {
    fn validate(&self) -> Result<()> {
        Chip::parse(&self.query)?;
        if !matches!(self.sort.as_str(), "capture" | "newest" | "path" | "rating")
            || self.decision > 4
        {
            return Err("Invalid filter state".into());
        }
        Ok(())
    }
}
impl Catalogue {
    pub fn save_filter(&self, name: &str, filter: &SavedFilter) -> Result<()> {
        filter.validate()?;
        if name.trim().is_empty() {
            return Err("Filter name is empty".into());
        }
        self.db.execute("INSERT INTO filters(name,query,sort,view,decision) VALUES(?,?,?,?,?)
            ON CONFLICT(name) DO UPDATE SET query=excluded.query,sort=excluded.sort,view=excluded.view,decision=excluded.decision",
            params![name,filter.query,filter.sort,filter.view,filter.decision])?;
        Ok(())
    }
    pub fn saved_filters(&self) -> Result<Vec<(String, SavedFilter)>> {
        let mut stmt = self
            .db
            .prepare("SELECT name,query,sort,view,decision FROM filters ORDER BY name")?;
        Ok(stmt
            .query_map([], |r| {
                Ok((
                    r.get(0)?,
                    SavedFilter {
                        query: r.get(1)?,
                        sort: r.get(2)?,
                        view: r.get(3)?,
                        decision: r.get(4)?,
                    },
                ))
            })?
            .collect::<rusqlite::Result<_>>()?)
    }
    pub fn remember_filter(&self, filter: &SavedFilter) -> Result<()> {
        filter.validate()?;
        let tx = self.db.unchecked_transaction()?;
        tx.execute(
            "DELETE FROM recent_filters WHERE query=? AND sort=? AND view IS ? AND decision=?",
            params![filter.query, filter.sort, filter.view, filter.decision],
        )?;
        tx.execute(
            "INSERT INTO recent_filters(query,sort,view,decision) VALUES(?,?,?,?)",
            params![filter.query, filter.sort, filter.view, filter.decision],
        )?;
        tx.execute("DELETE FROM recent_filters WHERE id NOT IN (SELECT id FROM recent_filters ORDER BY id DESC LIMIT 10)",[])?;
        tx.commit()?;
        Ok(())
    }
    pub fn recent_filters(&self) -> Result<Vec<SavedFilter>> {
        let mut stmt = self
            .db
            .prepare("SELECT query,sort,view,decision FROM recent_filters ORDER BY id DESC")?;
        Ok(stmt
            .query_map([], |r| {
                Ok(SavedFilter {
                    query: r.get(0)?,
                    sort: r.get(1)?,
                    view: r.get(2)?,
                    decision: r.get(3)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?)
    }
}
