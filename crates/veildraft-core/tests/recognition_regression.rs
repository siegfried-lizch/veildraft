//! 人工构造的机构、人名和跨文件回归。所有位置按原文 UTF-8 字节断言。
use veildraft_core::{
    document::{Format, Input, Options, Policy},
    model::{Kind, Project},
    ner::{self, EntityModel, Prediction, Suggestion},
};

fn words<'a>(s: &'a str, kind: &str) -> Vec<&'a str> {
    ner::recognize(s)
        .into_iter()
        .filter(|h| h.kind == kind)
        .map(|h| &s[h.start..h.end])
        .collect()
}

const ORG: &str = "霁屿幻舟有限公司";

#[test]
fn left_edges() {
    assert_eq!(words("股东为和舟星屿有限公司", "org"), ["和舟星屿有限公司"]);
    let leads = "或 或者 自 从 源于 来源于 主要来源于 主要经营业绩来源于 包含 主要包含 主要包括 涵盖 重要子公司 其子公司 核心子公司 主要子公司 参股子公司 下属子公司 全资及控股子公司 子公司 孙公司 母公司 控股股东 实际控制人 成功发行 发行 承销 认购 申购 托管 成立 组建 发起设立 新设 出资 受让 非公开协议转让 协议转让 转让 划入 并入 合并 吸收合并 聘任 委任 任命 选聘 解聘 投资 拟投资 于";
    let missed: Vec<_> = leads
        .split_whitespace()
        .filter(|lead| words(&format!("{lead}{ORG}"), "org") != [ORG])
        .collect();
    assert!(missed.is_empty(), "修复左切引导词 {missed:?}");
    assert_eq!(
        words(&format!("幻屿星汀有限公司或者{ORG}"), "org"),
        ["幻屿星汀有限公司", ORG]
    );
    assert_eq!(
        words(&format!("于幻屿市{ORG}"), "org"),
        [format!("幻屿市{ORG}")]
    );
}

#[test]
fn protected_brands() {
    for w in [
        "霁屿创业投资合伙企业（有限合伙）",
        "霁屿投资发展有限公司",
        "霁屿和舟科技有限公司",
        "霁屿投资于舟科技有限公司",
        "霁屿投资管理服务有限公司",
        "呼和浩特霁屿幻舟有限公司",
        "广西壮族自治区霁屿幻舟有限公司",
        "自贡霁屿幻舟有限公司",
        "于都霁屿幻舟有限公司",
        "霁于幻舟有限公司",
        "于舟科技有限公司",
        "和舟星屿有限公司",
        "星和智造有限公司",
        "霁屿和泰有限公司",
        "霁屿自控科技有限公司",
        "投资管理服务有限公司",
        "投资咨询科技有限公司",
        "投资星屿有限公司",
        "霁屿（成立发行）有限公司",
        "霁屿（转让受让）有限公司",
        "霁屿（或包含聘任）有限公司",
        "霁屿（于和投资）有限公司",
    ] {
        assert_eq!(words(w, "org"), [w], "保护字号与括号 {w}");
    }
}

#[test]
fn fake_people() {
    for s in [
        "公司设董事长一名",
        "法定代表人的说明",
        "经董事长批准同意",
        "法定代表人或主要负责",
        "联系人信息",
        "借款人余额占",
        "经办律师",
        "签字律师",
        "复核意见",
        "制表时间",
        "经办王澄",
        "签字李霁",
        "复核张澄",
        "制表赵霁",
        "联系人：人员",
        "经办人|姓名|金额",
        "联系人：姓名",
        "借款人：余额占",
        "董事长：批准同意",
        "由余额占负责",
        "余额占认为",
        "通知余额占。",
        "姓名|列\n余额占|甲",
    ] {
        assert!(words(s, "person").is_empty(), "过滤普通词 {s}");
    }
    for c in "的或及与和为系由对就一二三四五六七八九十不无未已拟应可须其该本各等".chars()
    {
        assert!(words(&format!("联系人：{c}晓"), "person").is_empty(), "{c}");
    }
    assert_eq!(words("由余额占、张霁列席", "person"), ["张霁"]);
}

#[test]
fn real_people() {
    for (s, w) in [
        ("联系人：郜星岚", "郜星岚"),
        ("经办：张霁", "张霁"),
        ("复核\t李澄", "李澄"),
        ("签字:郜星岚", "郜星岚"),
        ("制表：郜星岚", "郜星岚"),
        ("联系人|郜星岚|", "郜星岚"),
        ("董事长司马晴", "司马晴"),
        ("借款人余星", "余星"),
        ("经办人李澄", "李澄"),
        ("李律师", "李律师"),
        ("于晓认为", "于晓"),
    ] {
        assert_eq!(words(s, "person"), [w], "保留合成姓名 {s}");
    }
}

#[test]
fn batch_binds_clean_suffix_before_registration() {
    let p = Project::new("合成".into()).unwrap();
    let dirty = format!("拟定方案后拟承接{ORG}（以下简称“霁屿幻舟”）。");
    let clean = format!("{ORG}。");
    let policy = Policy::default();
    for texts in [[&dirty, &clean], [&clean, &dirty]] {
        let inputs = texts.map(|s| Input {
            data: s.as_bytes(),
            format: Format::Txt,
            policy: &policy,
        });
        let report = p.doc_inspect_files(&inputs);
        let first = &report[usize::from(texts[0] == &clean)]
            .as_ref()
            .unwrap()
            .fragments[0];
        assert_eq!(&first.text[first.candidates.bindings[0].full.clone()], ORG);
        let mut fresh = p.clone();
        let export = fresh
            .doc_export_masked(&inputs, &Options::default())
            .unwrap();
        assert_eq!(fresh.entities().len(), 1);
        assert!(
            export
                .files
                .iter()
                .any(|f| String::from_utf8_lossy(&f.data).contains("拟承接[公司"))
        );
    }
    assert_eq!(words(&format!("拟承接{ORG}。{ORG}"), "org"), [ORG, ORG]);
}

struct Evidence(&'static str, &'static str, f32);
impl EntityModel for Evidence {
    fn suggest(&self, _: &str) -> veildraft_core::Result<Vec<Suggestion>> {
        Ok(vec![])
    }
    fn predict(&self, t: &str, _: &dyn Fn() -> bool) -> veildraft_core::Result<Vec<Prediction>> {
        Ok(t.find(self.0)
            .map(|a| Prediction {
                range: a..a + self.0.len(),
                label: self.1,
                score: self.2,
            })
            .into_iter()
            .collect())
    }
}
#[test]
fn model_edges_and_safety() {
    let p = Project::new("合成".into()).unwrap();
    for (prefix, cut) in [
        ("承接", true),
        ("近期多次联合走访", true),
        ("近期多次联合走访随后再次联络", false),
        ("近期多次联合持续积极共同走访", false),
        ("近期多次联合持续积极走访", true),
        ("新", false),
        ("新霁屿", false),
        ("星屿市", false),
        ("幻屿省", false),
        ("上海", false),
        ("中国", false),
        ("国家", false),
        ("霁屿集团", false),
        ("科技", false),
        ("霁屿", false),
        ("第1号", false),
        ("（幻屿）", false),
        ("星屿资本", false),
    ] {
        let s = format!("😀{prefix}{ORG}（简称“霁屿幻舟”）");
        let d = p
            .detect_with_model(&s, &Evidence(ORG, "org", 0.95))
            .unwrap();
        let want = if cut {
            ORG
        } else {
            &s["😀".len()..s.find("（简称").unwrap()]
        };
        let h = d.hits.iter().find(|h| h.kind == "org").unwrap();
        assert_eq!(&s[h.start..h.end], want, "{prefix}");
        assert_eq!(&s[d.bindings[0].full.clone()], want);
    }
    let s = format!("承接{ORG}");
    for e in [
        Evidence(ORG, "org", 0.84),
        Evidence("霁屿幻舟", "org", 0.99),
        Evidence(ORG, "alias", 0.99),
    ] {
        assert_eq!(p.detect_with_model(&s, &e).unwrap().hits[0].start, 0);
    }
    for prefix in [
        "星屿市",
        "幻屿省",
        "江苏",
        "霁屿集团",
        "霁屿科技",
        "资本",
        "投资发展",
        "（霁屿）",
        "第1号",
        "新",
        "霁屿",
    ] {
        let longer = format!("{prefix}{ORG}");
        assert_eq!(
            words(&format!("{longer}。{ORG}"), "org"),
            [longer.as_str(), ORG]
        );
    }
    let mut p = p;
    p.add(Kind::Company, s.clone(), vec![]).unwrap();
    assert_eq!(
        p.detect_with_model(&s, &Evidence(ORG, "org", 1.))
            .unwrap()
            .hits[0]
            .start,
        0
    );
}

#[test]
fn only_weak_people_without_signal_go_to_review() {
    let p = Project::new("合成".into()).unwrap();
    for s in ["联系人余项", "由余项负责", "余项认为"] {
        assert_eq!(words(s, "person"), ["余项"]);
        for (e, review) in [
            (Evidence("无预测", "org", 0.99), true),
            (Evidence("项", "person", 0.01), false),
        ] {
            let d = p.detect_with_model(s, &e).unwrap();
            assert!(
                d.hits.iter().any(|h| h.kind == "person"
                    && &s[h.start..h.end] == "余项"
                    && h.review == review),
                "{s} {review}"
            );
        }
    }
    for s in [
        "联系人：余项",
        "余项律师",
        "余总",
        "余项、李霁列席",
        "姓名|次序\n余项|甲",
        "联系人张星岚",
        "由余项负责。联系人：余项。",
    ] {
        let d = p
            .detect_with_model(s, &Evidence("无预测", "org", 1.))
            .unwrap();
        assert!(
            !d.hits.is_empty() && d.hits.iter().all(|h| !h.review),
            "{s}"
        );
    }
}

#[test]
fn page_headers_and_table_ordinals_are_not_names() {
    use veildraft_core::document::MaskPlan;
    let p = Project::new("星屿".into()).unwrap();
    for prefix in [
        "128\u{c}",
        "1-1-34\u{c}",
        "27  ",
        "2\t",
        "15 ",
        "2.4.6 ",
        "（二） ",
    ] {
        let s = format!("{prefix}{ORG}");
        assert_eq!(words(&s, "org"), [ORG], "{prefix:?}");
        let doc = p
            .doc_inspect_files(&[Input {
                data: s.as_bytes(),
                format: Format::Txt,
                policy: &Policy::default(),
            }])
            .pop()
            .unwrap()
            .unwrap();
        let mut plan = MaskPlan::new(&p).unwrap();
        plan.include(doc.file, &doc.fragments).unwrap();
        assert!(plan.tag(ORG).is_some());
    }
    for word in [
        "27号霁屿科技有限公司",
        "星屿 霁舟有限公司",
        "霁屿（第2期）有限公司",
    ] {
        assert_eq!(words(word, "org"), [word]);
    }
}

#[test]
fn prose_glossaries_and_financial_relationships() {
    for lead in [
        "资产来源主要是",
        "现由",
        "股权整体注入至",
        "企业参股公司",
        "其关联方",
        "任期内兼任",
        "曾出任",
        "鉴于",
        "拟受聘于",
        "释义项指",
        "前身为",
        "分别向",
        "原名为",
        "主要客户包括",
        "新增供应商",
        "截至上期末持有的",
        "由其子公司",
        "股东及其",
        "第一大股东",
        "本期新设子公司",
        "原告与被告",
        "受托机构为",
    ] {
        assert_eq!(words(&format!("{lead}{ORG}"), "org"), [ORG], "{lead}");
    }
    for s in [
        "指舟光电有限公司",
        "任舟智能有限公司",
        "受光技术有限公司",
        "和舟幻屿有限公司",
        "原野霁屿科技有限公司",
        "星屿科技投资集团有限公司",
        "前程投资管理有限公司",
        "星屿指标技术有限公司",
        "星屿及第科技有限公司",
        "霁屿（兼任参股）有限公司",
    ] {
        assert_eq!(words(s, "org"), [s], "{s}");
    }
}

#[test]
fn accounting_and_job_titles_are_not_people() {
    for s in [
        "董事会认为可行。",
        "董事会、监事会及股东大会。",
        "董事、董事会秘书。",
        "董事及经理列席。",
        "审计部主任。",
        "任职期间担任其董事长。",
        "董事或董事长。",
        "期间费用总体上升。",
        "付款余额占总额。",
        "累计总资产。",
        "预付费总额增加。",
        "本项目的总体情况。",
        "由董事长主持。",
        "聘任总经理。",
        "根据交易日确认收入。",
        "在交易价格确认后。",
        "经交易双方确认。",
        "确认交易事项。",
        "经办人：高级管理人员",
        "董事会负责。",
        "截至期末资金总量。",
        "累计占总资产比例。",
        "高级管理人员、董事。",
        "期末资金余额总规模。",
        "贷款担保、现金担保、经营租赁、应收融资租赁。",
    ] {
        assert!(words(s, "person").is_empty(), "{s}");
    }
    for (s, n) in [
        ("安星屿女士签收。", "安星屿"),
        ("请余总签收。", "余总"),
        ("王总和李律师", "王总"),
        ("高霁主任签署。", "高霁"),
        ("任星屿董事长。", "任星屿"),
        ("董霁与程总出席。", "程总"),
        ("方澄、计晓列席。", "计晓"),
        ("联系人：金霁", "金霁"),
        ("由余项负责", "余项"),
    ] {
        assert!(words(s, "person").contains(&n), "{s}");
    }
}

#[test]
fn financial_products_and_generic_guarantees() {
    for s in [
        "贷款担保。",
        "现金担保。",
        "贸易融资担保。",
        "经营租赁。",
        "应收融资租赁。",
        "下设合伙企业。",
    ] {
        assert!(words(s, "org").is_empty(), "{s}");
    }
    for s in [
        "霁屿融资担保有限公司",
        "霁屿融资租赁有限公司",
        "幻舟担保",
        "霁屿信托计划",
    ] {
        assert_eq!(words(s, "org"), [s]);
    }
}

#[test]
fn dates_ownership_and_column_boundaries() {
    for lead in [
        "2097年度",
        "2097 年度",
        "2097年末",
        "2097年9月至今任",
        "2097年被",
        "虚拟受托管理人",
        "已设立了",
        "出资方",
        "股权注资至",
        "此外",
        "方案要求汇缴",
        "虚拟申报方 指",
        "另有资金拆借方",
        "授信对象为",
        "继续减持",
        "新聘发行人律师",
        "评级结果 ",
        "确认租赁于",
        "服务方现名",
        "此外拥有",
        "企业以其",
        "受聘任职于",
        "评估对象为",
        "前述",
        "接受了",
    ] {
        assert_eq!(words(&format!("{lead}{ORG}"), "org"), [ORG], "{lead}");
    }
    for prefix in [
        "受",
        "被",
        "现",
        "同时",
        "指",
        "除",
        "聘",
        "关联方",
        "控股方",
        "以",
    ] {
        let s = format!("{prefix}{ORG}。{ORG}。");
        assert_eq!(words(&s, "org"), [ORG, ORG], "{prefix}");
    }
    for brand in [
        "现象霁舟有限公司",
        "指间幻舟有限公司",
        "受光科技有限公司",
        "原野霁舟有限公司",
        "和舟霁屿有限公司",
        "年度星岚有限公司",
        "投资管理有限公司",
        "幻舟（主要是）科技有限公司",
    ] {
        assert_eq!(words(brand, "org"), [brand]);
    }
}

#[test]
fn titles_inside_financial_and_engineering_terms() {
    for s in [
        "试算余额汇总后复核。",
        "会计二部主任。",
        "技术三部总监。",
        "工程组主任。",
        "该工程资金经理。",
        "该处工程总 公 司。",
        "本月项目总建筑面积。",
        "聘任了总经理。",
        "按汇总表核算。",
        "收到的总费用。",
        "由于总债务降低。",
        "本次交易进行确认。",
        "交易均将纳入统计。",
        "预估总投资。",
        "工程资材经理。",
        "高级管理人员、董事会。",
    ] {
        assert!(words(s, "person").is_empty(), "{s}");
    }
    for (s, w) in [
        ("选择交易舟办理。", "易舟"),
        ("程霁经理已签字。", "程霁"),
        ("请张总和任主任核实。", "任主任"),
        ("许总的批复。", "许总"),
        ("金总出席。", "金总"),
        ("联系人：郜星屿澄", "郜星屿澄"),
        ("由李星屿澄、余霁列席。", "李星屿澄"),
    ] {
        assert!(words(s, "person").contains(&w), "{s}");
    }
}

#[test]
fn continuation_needs_a_name_not_an_adjacent_heading() {
    for lead in [
        "受让人承诺以",
        "持有人同意以",
        "资本投入以",
        "2097 年被",
        "变化后持有",
        "聘请外部估值机构",
        "受托管理人",
        "前述股东",
        "经办律师已核查",
        "前述法人",
        "确认租赁于",
        "2097年至今任",
        "被告人",
        "公司承诺",
    ] {
        assert_eq!(words(&format!("{lead}{ORG}"), "org"), [ORG], "{lead}");
    }
    for header in ["基本信息", "简要履历", "任职情况", "限售期限", "关联方名称"]
    {
        for sep in ["\n", "  "] {
            assert_eq!(
                words(&format!("由{header}{sep}{ORG}。"), "org"),
                [ORG],
                "{header}{sep:?}"
            );
        }
    }
    for s in [
        "签字：指间霁屿有限公司",
        "名称 指间霁屿有限公司",
        "名称：指间霁屿有限公司",
    ] {
        assert_eq!(words(s, "org"), ["指间霁屿有限公司"], "{s}");
    }
    let wrapped = "幻屿星澄科技有限公司。幻屿\n星澄科技有限公司。";
    assert_eq!(
        words(wrapped, "org"),
        ["幻屿星澄科技有限公司", "幻屿\n星澄科技有限公司"]
    );
}

#[test]
fn totals_split_by_layout_are_not_surnames() {
    for s in [
        "工程总\n公司。",
        "发生总费 用。",
        "公布总收入。",
        "由书记担任。",
        "拟选许总书记。",
        "计入总负 债。",
    ] {
        assert!(words(s, "person").is_empty(), "{s}");
    }
}

#[test]
fn broken_columns_and_relative_clauses() {
    for s in [
        "监事、高级管\n理人员、董事。",
        "董事、监事、高级管 理人员。",
        "高级管理人员、监事。",
    ] {
        assert!(words(s, "person").is_empty(), "{s}");
    }
    for lead in [
        "虚拟公\n司",
        "参股公\n司",
        "2097 年至今任",
        "曾任职务\n",
        "简要履历说明\n",
        "持有人应当以",
        "控股方注资项目公司",
        "本期持有",
        "参与评定了",
        "本次签订了",
        "被",
        "审计机构：指",
        "第三方中介机构",
    ] {
        let t = format!("{lead}{ORG}。{ORG}。");
        assert_eq!(words(&t, "org"), [ORG, ORG], "{lead:?}");
    }
    for brand in [
        "有舟星屿科技有限公司",
        "现象霁屿科技有限公司",
        "以太霁屿科技有限公司",
        "指间星辰科技有限公司",
        "受光星辰科技有限公司",
        "被动星辰科技有限公司",
    ] {
        let shorter = &brand['有'.len_utf8()..];
        let text = format!("名称：{brand}。名称：{shorter}。");
        assert_eq!(words(&text, "org"), [brand, shorter]);
        let model = Evidence(shorter, "org", 1.);
        let p = Project::new("合成".into()).unwrap();
        let d = p.detect_with_model(brand, &model).unwrap();
        assert_eq!(&brand[d.hits[0].start..d.hits[0].end], brand);
    }
}

#[test]
fn safeguards_for_names_next_to_business_terms() {
    for s in [
        "霁屿第三方检测有限公司",
        "霁屿第三方支付科技有限公司",
        "霁屿（设立了）技术有限公司",
        "霁屿信息技术股份有限公司",
        "霁屿（承诺）智能有限公司",
        "霁屿投资控股有限公司",
    ] {
        assert_eq!(words(s, "org"), [s], "{s}");
    }
    for (s, w) in [
        ("李星如女士。", "李星如"),
        ("由方星如负责。", "方星如"),
        ("郑霁如认为应调整。", "郑霁如"),
        ("名单：高晓岚、郑霁如。", "郑霁如"),
        ("联系人：易星岚", "易星岚"),
    ] {
        assert!(words(s, "person").contains(&w), "{s}");
    }
}

#[test]
fn public_document_roles_and_verbs() {
    for lead in [
        "评级机构维持",
        "此次确定了",
        "方案参考了",
        "本人已认真阅读",
        "委托方查阅了",
        "拟聘机构审阅",
        "本次利用了",
        "此前聘用了",
        "发行人：指",
        "债券受托管理人：指",
        "承销机构：指",
        "金融机构持\n有",
        "2098\n年",
        "注册所指为",
        "委托方委托了",
        "第三方中介机构",
        "上次评估选取了",
        "为规范",
        "交易中受让了",
        "转让人应当以",
        "拟定了",
        "本次采用了",
        "年度汇总情况\n",
        "简要历史沿革\n",
    ] {
        let s = format!("{lead}{ORG}。{ORG}。");
        assert_eq!(words(&s, "org"), [ORG, ORG], "{lead:?}");
    }
    let s = format!("被{ORG}合并。");
    assert_eq!(words(&s, "org"), [ORG]);
    for brand in [
        "被动星屿科技有限公司",
        "现象霁屿科技有限公司",
        "星屿阅读科技有限公司",
        "霁屿规范管理有限公司",
        "星屿第三方检测有限公司",
        "和舟霁屿科技有限公司",
    ] {
        assert_eq!(words(brand, "org"), [brand]);
    }
}

#[test]
fn financial_glossary_and_passive_voice() {
    for lead in [
        "持有人范围以",
        "已阅读",
        "本次肯定了",
        "准确评价",
        "双方约定",
        "如实反映了",
        "律师已查阅",
        "相关关连人士",
        "供货商",
        "原料生产商",
        "虚拟客户\n",
        "明确约定了",
    ] {
        let s = format!("{lead}{ORG}。{ORG}。");
        assert_eq!(words(&s, "org"), [ORG, ORG], "{lead:?}");
    }
    for s in [format!("受{ORG}委托"), format!("被{ORG}收购")] {
        assert_eq!(words(&s, "org"), [ORG]);
    }
    let glossary = format!("主办券商：指{ORG}。\n外聘顾问：指{ORG}。");
    assert_eq!(words(&glossary, "org"), [ORG, ORG]);
    for s in [
        "星屿阅读技术有限公司",
        "星屿供应商管理有限公司",
        "受光技术有限公司",
        "指间科技有限公司",
        "被动光学技术有限公司",
        "星屿第三方支付科技有限公司",
    ] {
        assert_eq!(words(s, "org"), [s]);
    }
}

#[test]
fn coordinated_prose_and_split_job_labels() {
    for lead in [
        "整合",
        "补偿",
        "赔偿",
        "鉴定",
        "评价",
        "关于召开",
        "主办方申请和",
        "委托方向第三方",
        "原料药生产商",
        "合伙企业（有限合伙）是",
        "总经理 ",
        "在建工程\n",
    ] {
        let t = format!("{lead}{ORG}。{ORG}。");
        assert_eq!(words(&t, "org"), [ORG, ORG], "{lead:?}");
    }
    for w in [
        "星屿资产评估有限公司",
        "星屿技术整合有限公司",
        "霁屿质量评价中心有限公司",
        "霁屿工程有限公司",
        "霁屿生产商贸有限公司",
        "星屿司法鉴定服务有限公司",
        "霁屿经贸有限公司",
        "霁屿股权投资管理有限公司",
    ] {
        assert_eq!(words(w, "org"), [w], "{w}");
    }
}

#[test]
fn standalone_industry_labels_do_not_extend_repeated_regional_names() {
    let full = "浙江幻屿云栖智造有限公司";
    for label in ["投资", "科技", "产业投资管理", "基金资产管理"] {
        let s = format!("登记：{full}。\n{label}\n{full}。");
        assert_eq!(words(&s, "org"), [full, full], "{label}");
    }
    for label in ["项目", "评估", "资产", "设备", "技术"] {
        let s = format!("{full}。由{label}\n{full}。");
        assert_eq!(words(&s, "org"), [full, full]);
    }
    let s = format!("{full}。幻屿科技\n{full}。");
    assert_eq!(
        words(&s, "org"),
        [full, "幻屿科技\n浙江幻屿云栖智造有限公司"]
    );
    let s = format!("科技{full}。{full}。科技\n{full}。");
    assert_eq!(
        words(&s, "org"),
        [
            "科技浙江幻屿云栖智造有限公司",
            full,
            "科技\n浙江幻屿云栖智造有限公司"
        ]
    );
}

#[test]
fn acting_for_an_adjacent_entity_requires_both_subject_and_predicate() {
    for tail in ["向对方付款", "支付服务费", "为其垫付税款"] {
        let s = format!("{ORG}代幻屿云舟设备有限公司{tail}。");
        assert_eq!(words(&s, "org"), [ORG, "幻屿云舟设备有限公司"]);
    }
    for s in [
        "名称：代星屿设备有限公司向对方付款。",
        "霁屿幻舟有限公司代星屿设备有限公司。",
        "霁屿幻舟有限公司代码云舟设备有限公司向对方付款。",
    ] {
        assert!(words(s, "org").last().unwrap().starts_with('代'));
    }
}
