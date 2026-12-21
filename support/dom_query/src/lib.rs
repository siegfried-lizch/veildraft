//! 仅用于 Tauri 2 的构建期 CSP 处理。输入为本仓库生成的 HTML。
//! 选择器范围与 tauri-utils::html2、tauri-codegen::context 对应。
#![forbid(unsafe_code)]

use html5ever::{
    Attribute, QualName, ns, parse_document, serialize, tendril::TendrilSink,
    tree_builder::create_element,
};
use markup5ever_rcdom::{Handle, Node, NodeData, RcDom, SerializableHandle};
use std::{cell::RefCell, rc::Rc};

pub struct Document {
    pub tree: Tree,
}

pub struct Tree(RcDom);
pub struct Element(Handle);
pub type NodeRef<'a> = Element;
pub struct Selection(Vec<Element>);

impl From<String> for Document {
    fn from(input: String) -> Self {
        let dom = parse_document(RcDom::default(), Default::default()).one(input);
        Self { tree: Tree(dom) }
    }
}

impl Tree {
    pub fn new_element(&self, tag: &str) -> Element {
        let name = QualName::new(None, ns!(html), tag.into());
        Element(create_element(&self.0, name, vec![]))
    }
}

impl Document {
    pub fn html(&self) -> String {
        let root = SerializableHandle::from(self.tree.0.document.clone());
        let mut bytes = Vec::new();
        serialize(&mut bytes, &root, Default::default()).expect("HTML 序列化失败");
        String::from_utf8(bytes).expect("HTML 编码异常")
    }

    pub fn html_root(&self) -> Element {
        self.select("html")
            .0
            .into_iter()
            .next()
            .expect("缺少 HTML 根节点")
    }

    pub fn head(&self) -> Option<Element> {
        self.select("head").0.into_iter().next()
    }

    pub fn select(&self, selector: &str) -> Selection {
        let matches: fn(&Element) -> bool = match selector {
            "head" => |e| e.is("head"),
            "html" => |e| e.is("html"),
            "style" => |e| e.is("style"),
            "script[src^='http']" => {
                |e| e.is("script") && e.attr("src").is_some_and(|s| s.starts_with("http"))
            }
            "script:not(:empty)" => |e| e.is("script") && !e.0.children.borrow().is_empty(),
            _ => panic!("Tauri 使用了未支持的选择器 {selector}，请核对 CSP 注入逻辑"),
        };
        let mut found = Vec::new();
        let mut stack = vec![self.tree.0.document.clone()];
        while let Some(node) = stack.pop() {
            stack.extend(node.children.borrow().iter().rev().cloned());
            let element = Element(node);
            if matches(&element) {
                found.push(element);
            }
        }
        Selection(found)
    }
}

impl Selection {
    pub fn nodes(&self) -> &[Element] {
        &self.0
    }

    pub fn iter(&self) -> std::slice::Iter<'_, Element> {
        self.0.iter()
    }
}

impl Element {
    fn is(&self, tag: &str) -> bool {
        matches!(&self.0.data, NodeData::Element { name, .. } if &*name.local == tag)
    }

    fn attrs(&self) -> &RefCell<Vec<Attribute>> {
        let NodeData::Element { attrs, .. } = &self.0.data else {
            panic!("仅元素具有属性");
        };
        attrs
    }

    pub fn attr(&self, key: &str) -> Option<String> {
        self.attrs()
            .borrow()
            .iter()
            .find(|a| &*a.name.local == key)
            .map(|a| a.value.to_string())
    }

    pub fn set_attr(&self, key: &str, value: &str) {
        let mut attrs = self.attrs().borrow_mut();
        if let Some(attr) = attrs.iter_mut().find(|a| &*a.name.local == key) {
            attr.value = value.into();
        } else {
            attrs.push(Attribute {
                name: QualName::new(None, ns!(), key.into()),
                value: value.into(),
            });
        }
    }

    pub fn append_child(&self, child: &Self) {
        child.0.parent.set(Some(Rc::downgrade(&self.0)));
        self.0.children.borrow_mut().push(child.0.clone());
    }

    pub fn prepend_child(&self, child: &Self) {
        child.0.parent.set(Some(Rc::downgrade(&self.0)));
        self.0.children.borrow_mut().insert(0, child.0.clone());
    }

    pub fn set_text(&self, text: &str) {
        self.0.children.borrow_mut().clear();
        self.append_child(&Self(Node::new(NodeData::Text {
            contents: RefCell::new(text.into()),
        })));
    }

    // HTML script 和 style 内容为原始文本。
    pub fn text(&self) -> String {
        let mut text = String::new();
        for node in self.0.children.borrow().iter() {
            if let NodeData::Text { contents } = &node.data {
                text.push_str(&contents.borrow());
            }
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csp_preserves_raw_script_and_local_asset_paths() {
        let doc = Document::from(String::from(
            r#"<!doctype html><script src="/assets/a.js"></script><script>if (a < b) f()</script><style>p{}</style>"#,
        ));
        assert!(doc.select("script[src^='http']").nodes().is_empty());
        let inline = doc.select("script:not(:empty)");
        assert_eq!(inline.nodes().len(), 1);
        assert_eq!(inline.nodes()[0].text(), "if (a < b) f()");
        doc.select("style").nodes()[0].set_attr("nonce", "abc");
        let html = doc.html();
        assert!(html.contains(r#"<style nonce="abc">p{}</style>"#));
        assert!(html.contains(r#"src="/assets/a.js""#));
        assert!(html.contains("if (a < b) f()"));
    }

    #[test]
    fn head_and_nonce_mutations_are_serialized() {
        let doc = Document::from(String::from(
            "<script src='https://example.invalid/test'></script>",
        ));
        let meta = doc.tree.new_element("meta");
        meta.set_attr("content", "a&b");
        doc.head().unwrap().prepend_child(&meta);
        doc.select("script[src^='http']").nodes()[0].set_attr("nonce", "123");
        assert!(doc.html().contains(r#"<head><meta content="a&amp;b">"#));
        assert!(doc.html().contains(r#"nonce="123""#));
    }

    #[test]
    #[should_panic(expected = "未支持的选择器")]
    fn unknown_selector_stops_build() {
        Document::from(String::new()).select("*");
    }
}
