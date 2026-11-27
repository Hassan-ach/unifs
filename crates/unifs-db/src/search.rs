use rusqlite::Connection;
use unifs_types::NodeId;

use crate::database::uuid_text;
use crate::error::Error;
use crate::model::SearchHit;

fn query_terms(query: &str) -> Vec<String> {
    let mut terms = Vec::new();
    let mut current = String::new();
    for character in query.chars() {
        if character.is_alphanumeric() {
            current.push(character);
        } else if !current.is_empty() {
            terms.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        terms.push(current);
    }
    terms
}

fn match_expression(terms: &[String]) -> String {
    terms
        .iter()
        .map(|term| format!("\"{}\"*", term.replace('"', "\"\"")))
        .collect::<Vec<_>>()
        .join(" ")
}

pub(crate) fn search(conn: &Connection, query: &str, limit: u32) -> Result<Vec<SearchHit>, Error> {
    if limit == 0 {
        return Ok(Vec::new());
    }
    let terms = query_terms(query);
    if terms.is_empty() {
        return Ok(Vec::new());
    }
    let expression = match_expression(&terms);
    let mut statement = conn.prepare(
        "SELECT n.node_id, n.name
         FROM node_names
         JOIN nodes n ON lower(hex(n.node_id)) = node_names.node_id
         WHERE node_names MATCH ?1
         ORDER BY bm25(node_names), n.node_id
         LIMIT ?2",
    )?;
    let rows = statement.query_map(rusqlite::params![expression, i64::from(limit)], |row| {
        Ok((row.get::<_, Vec<u8>>(0)?, row.get::<_, String>(1)?))
    })?;
    let raw = rows.collect::<Result<Vec<_>, _>>()?;
    raw.into_iter()
        .map(|(node_id, name)| {
            Ok(SearchHit {
                node_id: NodeId::parse_str(&uuid_text(&node_id)?).map_err(|_| Error::decode())?,
                name,
            })
        })
        .collect()
}
