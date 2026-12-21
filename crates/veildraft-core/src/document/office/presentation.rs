use super::*;

pub(super) fn content(path: &str) -> bool {
    path.ends_with(".xml")
        && [
            "ppt/slides/slide",
            "ppt/notesslides/notesslide",
            "ppt/comments/comment",
        ]
        .iter()
        .any(|p| path.starts_with(p))
}

pub(super) fn thumbnail(path: &str) -> bool {
    path.trim_start_matches('/')
        .to_ascii_lowercase()
        .starts_with("docprops/")
        && image(path)
}

pub(super) fn preflight(parts: &Parts, policy: &Policy) -> Result<()> {
    for path in parts.keys() {
        let lower = path.to_ascii_lowercase();
        if policy.workbooks.is_none()
            && lower.starts_with("ppt/embeddings/")
            && lower.ends_with(".xlsx")
        {
            return Err(Error::Risk {
                kind: crate::RiskKind::Workbook,
                part: None,
            });
        }
        if lower.starts_with("docprops/")
            && !lower.ends_with(".xml")
            && !thumbnail(path)
            && !lower.ends_with('/')
        {
            return Err(Error::Risk {
                kind: crate::RiskKind::PresentationProperties,
                part: None,
            });
        }
    }
    Ok(())
}

// 保留根元素及命名空间，清掉属性值、注释、处理指令和所有子树。
pub(super) fn properties(xml: &str, doc: &Document<'_>) -> Result<String> {
    let root = doc.root_element();
    let mut edits: Vec<_> = root
        .attributes()
        .map(|a| (a.range(), String::new()))
        .collect();
    for n in doc.root().children().chain(root.children()) {
        if n != root {
            edits.push((n.range(), String::new()));
        }
    }
    sorted(xml, edits)
}

fn author(n: Node<'_, '_>) -> bool {
    matches!(local(n), "cmAuthor" | "author" | "commentAuthor")
}
fn identifying(key: &str) -> bool {
    matches!(
        key,
        "name"
            | "initials"
            | "userId"
            | "providerId"
            | "email"
            | "displayName"
            | "author"
            | "userName"
    )
}
fn unsafe_chart(path: &str, tag: &str) -> bool {
    path.starts_with("ppt/charts/")
        && matches!(tag, "numLit" | "strLit" | "externalData" | "chartData")
}

impl Links {
    pub(super) fn clean(
        &self,
        path: &str,
        n: Node<'_, '_>,
        ole: bool,
        edits: &mut Vec<Edit>,
    ) -> Result<()> {
        let tag = local(n);
        if author(n) {
            for a in n.attributes().filter(|a| identifying(a.name())) {
                edits.push((a.range_value(), "匿名".into()));
            }
            for child in n.children() {
                edits.push((child.range(), String::new()));
            }
        }
        if tag == "externalData" && ole && self.is_book(path, n) {
            edits.push((n.range(), String::new()));
            return Ok(());
        }
        if unsafe_chart(path, tag) && !self.is_book(path, n) {
            return Err(Error::Risk {
                kind: crate::RiskKind::ChartSource,
                part: None,
            });
        }
        if matches!(tag, "hlinkClick" | "hlinkHover" | "hlinkMouseOver") {
            let outbound = n
                .attributes()
                .any(|a| a.name() == "id" && self.outbound(path, a.value()));
            let action = n.attribute("action").unwrap_or("");
            if outbound
                || (!action.is_empty()
                    && !action.starts_with("ppaction://hlinkshowjump?")
                    && action != "ppaction://hlinksldjump")
            {
                edits.push((n.range(), String::new()));
            }
        }
        if ole && tag == "oleObj" {
            let frame = n
                .ancestors()
                .find(|p| local(*p) == "graphicFrame")
                .unwrap_or(n);
            edits.push((frame.range(), String::new()));
        }
        Ok(())
    }
}

pub(super) fn verify(parts: &Parts, links: &Links) -> Result<()> {
    preflight(
        parts,
        &Policy {
            workbooks: Some(WorkbookPolicy::Mask),
            ..Default::default()
        },
    )?;
    for (path, bytes) in parts {
        if thumbnail(path) {
            return Err(Error::Risk {
                kind: crate::RiskKind::Thumbnail,
                part: None,
            });
        }
        if !xml_part(path) {
            continue;
        }
        let doc = parse(utf8(bytes)?)?;
        if path.to_ascii_lowercase().starts_with("docprops/")
            && (doc.root_element().attributes().len() != 0 || doc.root_element().has_children())
        {
            return Err(Error::Risk {
                kind: crate::RiskKind::Properties,
                part: None,
            });
        }
        for n in doc.descendants().filter(Node::is_element) {
            if (author(n)
                && (n.has_children()
                    || n.attributes()
                        .any(|a| identifying(a.name()) && a.value() != "匿名")))
                || (unsafe_chart(path, local(n)) && !links.is_book(path, n))
            {
                return Err(Error::Risk {
                    kind: crate::RiskKind::ChartCache,
                    part: None,
                });
            }
        }
    }
    Ok(())
}
