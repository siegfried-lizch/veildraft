use veildraft_core::{Error, model::Project, ner::recognize, vault::Vault};

fn spans(text: &str) -> Vec<(&str, &'static str)> {
    recognize(text)
        .into_iter()
        .map(|h| (&text[h.start..h.end], h.kind))
        .collect()
}
fn one(text: &str, word: &str, kind: &str) {
    assert_eq!(
        spans(text),
        [(word, kind)],
        "请检查候选边界与重叠优先级 {text}"
    );
}

#[test]
fn audit_career_and_brand_initials() {
    for (lead, full) in [
        ("我们审计了", "青瓷幻砂股份有限公司"),
        ("主要基于", "任舟智造有限公司"),
        ("控股子公司", "于星实业有限公司"),
        ("（三）", "江苏省雾谷投资管理有限公司"),
        (
            "2021年3月，任",
            "江苏星汀银行股份有限公司苏州经济开发区支行",
        ),
        ("2020 年 5 月至今任", "蓝霁系统技术有限公司"),
        ("先后任职于", "蓝霁会计师事务所（特殊普通合伙）"),
        ("2022年8月，于", "向海信息有限公司"),
        ("公司名称：", "任远投资有限公司"),
        ("公司名称：", "于归贸易有限公司"),
        ("", "霁湾并购股权投资基金合伙企业（有限合伙）"),
        ("", "霁湾证券股份有限公司云屿路证券营业部"),
        ("", "星与（江苏）资产管理有限公司"),
    ] {
        one(&format!("📎{lead}{full}。"), full, "org");
    }
}

#[test]
fn identifiers_need_context_and_complete_bounds() {
    assert_eq!(
        spans("星棠控股（09998.HK）"),
        [("星棠控股", "security_name"), ("09998.HK", "security")]
    );
    for word in ["909991.SH", "990001.SZ", "899991.BJ", "09998.HK", "9998.HK"] {
        one(&format!("证券代码为：{word}。"), word, "security");
    }
    for (text, word, kind) in [
        ("协议编号：XS-2026.001/A", "XS-2026.001/A", "contract"),
        ("合 同 编 号 为\nXZ000031", "XZ000031", "contract"),
        (
            "签订的编号为霁湾综授 990012 号",
            "霁湾综授 990012 号",
            "contract",
        ),
        ("电话 +86 10 0000 0001", "+86 10 0000 0001", "tel"),
        ("传真 +86-21-00000002", "+86-21-00000002", "tel"),
    ] {
        one(text, word, kind);
    }
    for text in [
        "证券代码：991111.HK",
        "股票代码：991111.45",
        "合同编号2025-12-31",
        "合同号：12345元",
        "合同编号12345%",
        "第123456条",
        "流水号：990001.SH",
        "流水号（990001.SH）",
        "证券代码：991111.SHX",
        "协议编号：8.2.10",
    ] {
        assert!(spans(text).is_empty(), "请排除非代码和不完整标识 {text}");
    }
}

#[test]
fn bilingual_glossary_unifies_one_owner() {
    for text in [
        "星桥智造\n指\n星桥智造科技有限公司（英文简称SQ TEST）\n星桥智造、SQ TEST。",
        "| 星桥智造 | SQ TEST | 指 | 星桥智造科技有限公司 |\n星桥智造、SQ TEST。",
        "星桥智造指星桥智造科技有限公司（英文简称SQ TEST）\n星桥智造、SQ TEST。",
    ] {
        let mut p = Project::new("合成".into()).unwrap();
        let out = p.mask_detected(text.as_bytes()).unwrap();
        assert_eq!(p.entities().len(), 1, "请检查释义列 {text}");
        assert_eq!(p.entities()[0].aliases.len(), 3, "请核对中英简称 {text}");
        assert_eq!(spans(text).iter().filter(|s| s.1 == "alias").count(), 4);
        assert_eq!(p.restore(&out).unwrap(), text.as_bytes());
    }
    for role in [
        "公司或本公司",
        "主承销商",
        "担保方",
        "甲方",
        "发行人",
        "受托管理人",
        "子公司",
        "受信\n人",
    ] {
        one(
            &format!("星桥智造有限公司（以下简称“{role}”）。{role}。"),
            "星桥智造有限公司",
            "org",
        );
    }
    let mut p = Project::new("合成".into()).unwrap();
    assert!(matches!(
        p.mask_detected("星桥智造有限公司（下称“星桥”）。星桥。".as_bytes()),
        Err(Error::Review)
    ));
    assert!(p.entities().is_empty());
}

#[test]
fn folded_spellings_survive_vault_reopen() {
    let mut p = Project::new("合成".into()).unwrap();
    let input = "📎我们审计了江苏霁湾科\r\n技有限公司（以\n下简称“霁湾\n科技”）。霁湾科技、江苏霁湾科技有限公司。";
    assert_eq!(
        spans(input),
        [
            ("江苏霁湾科\r\n技有限公司", "org"),
            ("霁湾\n科技", "alias"),
            ("霁湾科技", "alias"),
            ("江苏霁湾科技有限公司", "org")
        ]
    );
    let out = p.mask_detected(input.as_bytes()).unwrap();
    assert_eq!(p.entities().len(), 1);
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("synthetic");
    let (v, key) = Vault::create(&dir, p, "synthetic-password".into()).unwrap();
    drop(v);
    let mut v = Vault::recover(&dir, key).unwrap();
    assert_eq!(v.project_mut().restore(&out).unwrap(), input.as_bytes());
    for text in [
        "项目进度\n霁湾科技有限公司",
        "星灯投资。\n霁湾科技有限公司",
        "星灯投资\t\n霁湾科技有限公司",
        "星灯投资\n\n霁湾科技有限公司",
    ] {
        one(text, "霁湾科技有限公司", "org");
    }
    for name in [
        "霁湾股份有限公\n司",
        "霁湾会计师事务所（特殊普\n通合伙）",
        "霁湾银行股份有限公司苏州分\n行",
    ] {
        one(name, name, "org");
    }
}

#[test]
fn places_regulations_and_official_numbers() {
    for addr in [
        "星棠路 99 号 2 栋 3 层 301 室",
        "星棠产业园",
        "星棠大厦三\n十层/三十一层",
        "雾笺市星棠路以北、霁湾路以东",
    ] {
        one(&format!("住所：{addr}。"), addr, "address");
    }
    for text in [
        "位于星棠产业园改造项目",
        "《江苏省财政厅\n管理办法》",
        "证监会公告〔2025〕12号",
        "证监会令第 123 号",
    ] {
        assert!(
            spans(text).is_empty(),
            "请区分工程项目、书名、公文号 {text}"
        );
    }
    one("经霁湾仲裁院仲裁。", "霁湾仲裁院", "public");
    one(
        "（2024）最高法知民终999号",
        "（2024）最高法知民终999号",
        "case",
    );
}

#[test]
fn nested_region_and_job_guards() {
    for text in [
        "江苏省星棠投资集团",
        "苏州高新区星棠银行支行筹备处",
        "《上海证券交易所规则》",
        "南京市星棠路",
        "浙江省星棠产业园",
        "沪宁科技（上海）分部",
        "江苏省财发〔2025〕9号",
    ] {
        assert!(
            !spans(text).iter().any(|s| s.1 == "region"),
            "请阻止机构或地址内拆报 {text}"
        );
    }
    one(
        "江苏省星棠银行股份有限公司南京分行",
        "江苏省星棠银行股份有限公司南京分行",
        "org",
    );
    one("江苏省财政收入增长。", "江苏省", "region");
    assert_eq!(
        spans("江苏、浙江、广东。"),
        [("江苏", "region"), ("浙江", "region"), ("广东", "region")]
    );
    for text in [
        "曾任董事总经理",
        "担任主任工程师",
        "执行董事兼总经理",
        "常务副总经理",
    ] {
        assert!(
            !spans(text).iter().any(|s| s.1 == "person"),
            "请排除履历职称 {text}"
        );
    }
    for name in ["任经理", "于主任", "王律师", "欧阳律师"] {
        one(name, name, "person");
    }
}

#[test]
fn document_export_keeps_region_inside_wrapped_company() {
    use veildraft_core::document::{Options, Selection};
    let mut p = Project::new("折行文档".into()).unwrap();
    let opts = Options {
        included_regions: ["江苏省".into()].into(),
        ..Default::default()
    };
    let text = "📎江苏省星桥股份有限\r\n公司。位于江苏省。\n";
    let data = p.text_mask_inline(text, &opts, true).unwrap().data;
    let masked = String::from_utf8(data).unwrap();
    assert_eq!(
        masked, "📎[公司A异体1]。位于[地区A]。\n",
        "勾选独立地区也不得拆改折行公司"
    );
    assert_eq!(
        p.text_restore_inline(&masked, Selection::default(), false)
            .unwrap()
            .data,
        text.as_bytes()
    );
}
