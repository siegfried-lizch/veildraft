//! OPC 名称只解码一次，关系 ID 的作用域是源部件。写回时沿用 ZIP 的物理名称。
use super::*;

pub(in crate::document) fn decode(s: &str) -> Result<String> {
    let mut bytes = Vec::with_capacity(s.len());
    let mut src = s.bytes();
    while let Some(c) = src.next() {
        let byte = if c == b'%' {
            let mut digit = || {
                src.next()
                    .and_then(|v| (v as char).to_digit(16))
                    .ok_or(Error::Document)
            };
            (digit()? * 16 + digit()?) as u8
        } else {
            c
        };
        if byte == 0 {
            return Err(Error::Document);
        }
        bytes.push(if byte == b'\\' { b'/' } else { byte });
    }
    String::from_utf8(bytes).map_err(invalid)
}

pub(super) fn resolve(dir: &str, target: &str) -> Result<String> {
    let path = decode(target.split('#').next().unwrap_or(""))?.to_lowercase();
    if path.contains(':') || path.starts_with("//") {
        return Err(Error::Document);
    }
    let mut names = if path.starts_with('/') {
        vec![]
    } else {
        dir.split('/').filter(|s| !s.is_empty()).collect::<Vec<_>>()
    };
    for p in path.split('/') {
        match p {
            "" | "." => {}
            ".." => {
                names.pop().ok_or(Error::Document)?;
            }
            _ => names.push(p),
        }
    }
    Ok(names.join("/"))
}
fn owner(path: &str) -> Result<(String, &str)> {
    let (dir, file) = path.rsplit_once("_rels/").ok_or(Error::Document)?;
    Ok((
        format!(
            "{dir}{}",
            file.strip_suffix(".rels").ok_or(Error::Document)?
        ),
        dir,
    ))
}

fn rel_attr(a: &roxmltree::Attribute<'_, '_>) -> bool {
    a.namespace().is_some_and(|ns| {
        ns.ends_with("/relationships")
            || (ns == "urn:schemas-microsoft-com:office:office" && a.name() == "relid")
    }) && !a.value().trim().is_empty()
}

struct Edge {
    target: Option<String>,
    kind: String,
}
#[derive(Default)]
pub(in crate::document) struct Links {
    edges: BTreeMap<String, BTreeMap<String, Edge>>,
    books: BTreeMap<String, BTreeSet<String>>,
    media: BTreeSet<String>,
}
impl Links {
    pub(super) fn read(parts: &Parts) -> Result<Self> {
        let mut links = Self::default();
        for (path, data) in parts.iter().filter(|(p, _)| p.ends_with(".rels")) {
            let (source, dir) = owner(path)?;
            let edges = links.edges.entry(source.clone()).or_default();
            for n in parse(utf8(data)?)?
                .root_element()
                .children()
                .filter(Node::is_element)
            {
                let id = n
                    .attribute("Id")
                    .filter(|v| !v.is_empty())
                    .ok_or(Error::Document)?;
                let kind = n
                    .attribute("Type")
                    .ok_or(Error::Document)?
                    .rsplit('/')
                    .next()
                    .unwrap_or("")
                    .to_ascii_lowercase();
                let target = if external(n) {
                    None
                } else {
                    Some(resolve(dir, n.attribute("Target").ok_or(Error::Document)?)?)
                };
                if matches!(
                    kind.as_str(),
                    "image" | "hdphoto" | "media" | "audio" | "video"
                ) && let Some(t) = &target
                {
                    links.media.insert(t.clone());
                }
                if matches!(kind.as_str(), "package" | "oleobject")
                    && target
                        .as_ref()
                        .is_some_and(|t| workbook(t) && parts.contains_key(t))
                {
                    for key in [path, &source] {
                        links
                            .books
                            .entry(key.clone())
                            .or_default()
                            .insert(id.into());
                    }
                }
                if edges.insert(id.into(), Edge { target, kind }).is_some() {
                    return Err(Error::Document);
                }
            }
        }
        Ok(links)
    }
    pub(super) fn is_book(&self, path: &str, n: Node<'_, '_>) -> bool {
        let Some(ids) = self.books.get(path) else {
            return false;
        };
        match local(n) {
            "Relationship" => n.attribute("Id").is_some_and(|id| ids.contains(id)),
            "oleObj" | "oleObject" | "OLEObject" | "externalData" => n
                .attributes()
                .any(|a| a.name() == "id" && rel_attr(&a) && ids.contains(a.value())),
            "object" => n
                .descendants()
                .any(|k| matches!(local(k), "oleObject" | "OLEObject") && self.is_book(path, k)),
            _ => false,
        }
    }
    pub(super) fn outbound(&self, path: &str, id: &str) -> bool {
        self.edges
            .get(path)
            .and_then(|e| e.get(id))
            .is_some_and(|e| e.target.is_none())
    }
    pub(super) fn images(&self) -> &BTreeSet<String> {
        &self.media
    }
    pub(super) fn prune(
        &self,
        parts: &mut Parts,
        policy: &Policy,
        changed: &mut BTreeSet<String>,
    ) -> Result<()> {
        let media = self.images();
        let mut removed: BTreeSet<_> = parts
            .keys()
            .filter(|p| {
                private_part(p)
                    || printer(p)
                    || policy.images == Some(Images::Remove)
                        && (image(p) || media.contains(p.as_str()))
                    || policy.strip_ole && embedded(p, media)
                    || policy.workbooks == Some(WorkbookPolicy::Strip) && workbook(p)
            })
            .cloned()
            .collect();
        for e in self.edges.values().flat_map(|m| m.values()) {
            if matches!(e.kind.as_str(), "thumbnail" | "printersettings")
                && let Some(t) = &e.target
            {
                removed.insert(t.clone());
            }
        }
        for path in parts.keys().filter(|p| p.ends_with(".rels")) {
            if removed.contains(&owner(path)?.0) {
                removed.insert(path.clone());
            }
        }
        parts.retain(|p, _| !removed.contains(p));
        let mut cuts: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
        for (source, edges) in &self.edges {
            for (id, edge) in edges {
                if edge.target.as_ref().is_some_and(|t| removed.contains(t))
                    || matches!(
                        edge.kind.as_str(),
                        "thumbnail"
                            | "attachedtemplate"
                            | "customxml"
                            | "customxmlprops"
                            | "printersettings"
                    )
                    || policy.strip_ole && matches!(edge.kind.as_str(), "oleobject" | "package")
                    || policy.images == Some(Images::Remove)
                        && matches!(
                            edge.kind.as_str(),
                            "image" | "hdphoto" | "media" | "audio" | "video"
                        )
                {
                    cuts.entry(source).or_default().insert(id);
                }
            }
        }
        for (path, data) in parts.iter_mut().filter(|(p, _)| xml_part(p)) {
            let rels = path.ends_with(".rels");
            let source = if rels { owner(path)?.0 } else { path.clone() };
            let ids = cuts.get(source.as_str());
            if ids.is_none() && path != "[content_types].xml" {
                continue;
            }
            let xml = utf8(data)?;
            let doc = parse(xml)?;
            let mut edits = vec![];
            let mut bullets = BTreeSet::new();
            for n in doc.descendants().filter(Node::is_element) {
                if local(n) == "Override"
                    && removed.contains(&resolve(
                        "",
                        n.attribute("PartName").ok_or(Error::Document)?,
                    )?)
                {
                    edits.push((n.range(), String::new()));
                }
                let Some(ids) = ids else { continue };
                if rels {
                    if n.attribute("Id").is_some_and(|id| ids.contains(id)) {
                        edits.push((n.range(), String::new()));
                    }
                    continue;
                }
                for a in n
                    .attributes()
                    .filter(|a| rel_attr(a) && ids.contains(a.value()))
                {
                    if local(n) == "hyperlink" {
                        unwrap_tag(n, &mut edits);
                        continue;
                    }
                    if local(n) == "pageSetup" || a.name() == "blip" {
                        edits.push((a.range(), String::new()));
                        continue;
                    }
                    let container = container(n);
                    if container == doc.root_element()
                        || matches!(
                            local(container),
                            "body" | "p" | "r" | "sheetData" | "row" | "c" | "sld" | "spTree"
                        )
                    {
                        return Err(Error::Risk {
                            kind: crate::RiskKind::DanglingRelation,
                            part: Some(path.clone()),
                        });
                    }
                    if local(container) == "numPicBullet"
                        && let Some(id) = container
                            .attributes()
                            .find(|a| a.name() == "numPicBulletId")
                    {
                        bullets.insert(id.value());
                    }
                    // 样式矩阵按下标引用填充项，保留槽位。
                    let replacement = if local(container) == "blipFill" {
                        format!("<{}noFill/>", prefix(xml, container))
                    } else {
                        String::new()
                    };
                    edits.push((container.range(), replacement));
                }
            }
            if !bullets.is_empty() {
                for n in doc.descendants().filter(|n| {
                    local(*n) == "lvlPicBulletId"
                        && n.attributes()
                            .any(|a| a.name() == "val" && bullets.contains(a.value()))
                }) {
                    edits.push((n.range(), String::new()));
                }
            }
            if !edits.is_empty() {
                *data = sorted(xml, edits)?.into_bytes();
                changed.insert(path.clone());
            }
        }
        Ok(())
    }
    pub(super) fn validate(&self, parts: &Parts) -> Result<()> {
        for (source, edges) in &self.edges {
            if !source.is_empty() && !parts.contains_key(source) {
                return Err(Error::Document);
            }
            for edge in edges.values() {
                let Some(target) = &edge.target else {
                    return Err(Error::Risk {
                        kind: crate::RiskKind::ExternalRelation,
                        part: Some(source.clone()),
                    });
                };
                if !parts.contains_key(target) {
                    return Err(Error::Document);
                }
            }
        }
        for (path, data) in parts.iter().filter(|(p, _)| xml_part(p)) {
            for n in parse(utf8(data)?)?.descendants().filter(Node::is_element) {
                if local(n) == "Override"
                    && !parts.contains_key(&resolve(
                        "",
                        n.attribute("PartName").ok_or(Error::Document)?,
                    )?)
                {
                    return Err(Error::Document);
                }
                if n.attributes().filter(rel_attr).any(|a| {
                    !self
                        .edges
                        .get(path)
                        .is_some_and(|ids| ids.contains_key(a.value()))
                }) {
                    return Err(Error::Risk {
                        kind: crate::RiskKind::DanglingRelation,
                        part: Some(path.clone()),
                    });
                }
            }
        }
        Ok(())
    }
}

// 按引用向上找到可独立移除的对象。保留组合图形中的兄弟及 OLE 对象本身的预览框。
fn container<'a>(n: Node<'a, 'a>) -> Node<'a, 'a> {
    if let Some(b) = n.ancestors().find(|p| local(*p) == "numPicBullet") {
        return b;
    }
    if matches!(local(n), "OLEObject" | "oleObj" | "oleObject") {
        return n
            .ancestors()
            .find(|a| matches!(local(*a), "object" | "pict" | "graphicFrame"))
            .unwrap_or(n);
    }
    if let Some(pic) = n.ancestors().find(|p| local(*p) == "pic") {
        if pic
            .ancestors()
            .any(|p| matches!(local(p), "object" | "oleObj"))
        {
            return pic;
        }
        return pic
            .ancestors()
            .find(|a| {
                matches!(
                    local(*a),
                    "grpSp"
                        | "wgp"
                        | "drawing"
                        | "oneCellAnchor"
                        | "twoCellAnchor"
                        | "absoluteAnchor"
                )
            })
            .filter(|p| !matches!(local(*p), "grpSp" | "wgp"))
            .unwrap_or(pic);
    }
    if let Some(fill) = n.ancestors().find(|p| local(*p) == "blipFill") {
        return fill;
    }
    if local(n) == "imagedata"
        && let Some(p) = n.ancestors().find(|p| local(*p) == "pict")
        && !p
            .descendants()
            .any(|a| matches!(local(a), "OLEObject" | "textbox" | "group"))
    {
        return p;
    }
    n
}
