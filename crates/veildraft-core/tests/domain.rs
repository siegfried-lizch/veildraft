use proptest::prelude::*;
use rust_decimal::Decimal;
use std::collections::BTreeSet;
use veildraft_core::{Error, model::*};

fn project() -> Project {
    Project::new("虚构项目".into()).unwrap()
}

#[test]
fn aliases_roles_and_tombstones() {
    let mut p = project();
    let id = p
        .add(
            Kind::Company,
            "零号合成公司".into(),
            vec![
                (Form::Short, "合成零号".into()),
                (Form::Short, "甲方".into()),
                (Form::English, "Mock Zero".into()),
            ],
        )
        .unwrap();
    let line = "零号合成公司 合成零号 甲方 Mock Zero";
    let old = p.mask(line.as_bytes()).unwrap();
    assert_eq!(old, "[公司A] [公司A简称] 甲方 [公司A英文名]".as_bytes());
    p.add_aliases(id, vec![(Form::Short, "别名零号".into())])
        .unwrap();
    assert_eq!(
        p.mask("合成零号 别名零号".as_bytes()).unwrap(),
        "[公司A简称] [公司A简称2]".as_bytes()
    );
    p.retire(id).unwrap();
    let new = p
        .add(
            Kind::Company,
            "下个合成公司".into(),
            vec![
                (Form::Short, "下个合成".into()),
                (Form::Short, "合成二号".into()),
            ],
        )
        .unwrap();
    assert_ne!(new, id);
    assert_eq!(
        p.mask("下个合成公司 下个合成 合成二号".as_bytes()).unwrap(),
        "[公司B] [公司B简称1] [公司B简称2]".as_bytes()
    );
    assert_eq!(p.restore(&old).unwrap(), line.as_bytes());
}

#[test]
fn short_review_and_conflicts_are_transactional() {
    let mut p = project();
    let id = p
        .add(
            Kind::Company,
            "合成一号公司".into(),
            vec![(Form::Short, "合一".into())],
        )
        .unwrap();
    assert!(matches!(p.mask("合一".as_bytes()), Err(Error::Review)));
    assert!(p.mask("[公司A]".as_bytes()).is_err());
    assert!(p.mask(b"PK\x03\x04").is_err());
    assert!(p.mask(b"%PDF-1.7").is_err());
    assert!(p.mask(&[0xff]).is_err());
    assert!(p.batches().is_empty());
    p.confirm(id, "合一").unwrap();
    assert_eq!(p.mask("合一".as_bytes()).unwrap(), "[公司A简称]".as_bytes());
    assert!(
        p.add_aliases(
            id,
            vec![
                (Form::English, "Uncommitted".into()),
                (Form::Short, "合 一".into())
            ]
        )
        .is_err()
    );
    assert_eq!(p.entities()[0].aliases.len(), 2);
}

#[test]
fn shared_lists_and_normalized_residue() {
    let mut r = GlobalRules::default();
    r.block.insert("ABC合成".into());
    r.allow.insert("对外示例".into());
    for mut p in [project(), project()] {
        p.add(Kind::Person, "对外示例".into(), vec![]).unwrap();
        p.apply_rules(&r).unwrap();
        assert_eq!(
            p.mask("对外示例 ABC合成".as_bytes()).unwrap(),
            "对外示例 [敏感词A]".as_bytes()
        );
        for word in ["ＡＢＣ 合成", "A B\nC合成"] {
            let masked = p.mask(word.as_bytes()).unwrap();
            assert!(!String::from_utf8_lossy(&masked).contains("合成"));
            assert_eq!(p.restore(&masked).unwrap(), word.as_bytes());
        }
        let mut bad = r.clone();
        bad.allow.insert("ＡＢＣ合成".into());
        assert!(p.apply_rules(&bad).is_err());
        assert_eq!(p.rules().allow, r.allow);
        p.apply_rules(&GlobalRules::default()).unwrap();
        assert_eq!(p.mask("ABC合成".as_bytes()).unwrap(), "ABC合成".as_bytes());
    }
}

#[test]
fn batches_reject_missing_files_duplicate_locations_and_unmasked_anchors() {
    let mut p = project();
    let mut b = p
        .begin_batch(AmountMode::Scale, "合成接收方".into())
        .unwrap();
    assert!(p.export(b.clone()).is_err());
    b.add_file([1; 32]);
    b.add_file([2; 32]);
    let mut entry = AmountEntry {
        file: [1; 32],
        location: "A1".into(),
        original: "1.00".into(),
        exported: "1.39".into(),
        mode: AmountMode::Scale,
        public_anchor: true,
    };
    let mut bad = b.clone();
    bad.add_amount(entry.clone());
    assert!(p.export(bad).is_err());
    entry.mode = AmountMode::Mask;
    entry.exported = "[金额1]".into();
    b.add_amount(entry.clone());
    let mut duplicate = b.clone();
    duplicate.add_amount(entry.clone());
    assert!(p.export(duplicate).is_err());
    entry.file = [2; 32];
    b.add_amount(entry);
    assert!(project().export(b.clone()).is_err());
    p.export(b.clone()).unwrap();
    assert!(p.export(b).is_err());
    assert_eq!(p.batches().len(), 1);
}

#[test]
fn stable_labels_past_z() {
    let mut p = project();
    for i in 0..28 {
        let id = p
            .add(Kind::Company, format!("模拟公司{i}"), vec![])
            .unwrap();
        if i < 26 {
            p.retire(id).unwrap();
        }
    }
    assert_eq!(
        p.mask("模拟公司26 模拟公司27".as_bytes()).unwrap(),
        "[公司AA] [公司AB]".as_bytes()
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]
    #[test]
    fn mixed_unicode_round_trip(parts in prop::collection::vec(0usize..7,0..90)) {
        let mut p=project();
        p.add(Kind::Company,"星屿零号示例公司".into(),vec![(Form::Short,"星屿零号".into())]).unwrap();
        let atoms=["星屿零号","星屿零号示例公司","，","\r\n","\u{feff}","🍀","零"];
        let input=parts.iter().map(|&i| atoms[i]).collect::<String>();
        let masked=p.mask(input.as_bytes()).unwrap();
        prop_assert!(p.check_residue(&masked).is_ok());
        prop_assert_eq!(p.restore(&masked).unwrap(),input.as_bytes());
    }

    #[test]
    fn independent_factors(count in 1usize..32) {
        let mut p=project();
        let mut used=BTreeSet::new();
        for _ in 0..count {
            let mut b=p.begin_batch(AmountMode::Scale,String::new()).unwrap();
            let k=b.batch().factor.unwrap();
            prop_assert!((Decimal::new(113,2)..=Decimal::new(189,2)).contains(&k));
            prop_assert_ne!(k,Decimal::new(15,1));
            prop_assert!(used.insert(k));
            b.add_file([0;32]);
            p.export(b).unwrap();
        }
    }
}

#[test]
fn changed_full_same_output_requires_explicit_restore_batch() {
    use veildraft_core::document::{Format, Input, Options, Policy, Selection};
    let mut p = project();
    let a = "合成春屿科技有限公司";
    let b = "合成冬屿科技有限公司";
    let id = p.add(Kind::Company, a.into(), vec![]).unwrap();
    let policy = Policy::default();
    let export = |p: &mut Project, name: &str| {
        p.doc_export_masked(
            &[Input {
                format: Format::Txt,
                data: name.as_bytes(),
                policy: &policy,
            }],
            &Options::default(),
        )
        .unwrap()
    };
    let old = export(&mut p, a);
    p.rename_entity_full(id, b.into(), Kind::Company).unwrap();
    let new = export(&mut p, b);
    assert_eq!(old.files[0].data, new.files[0].data);
    let input = Input {
        format: Format::Txt,
        data: &new.files[0].data,
        policy: &policy,
    };
    assert!(matches!(
        p.doc_preview_restore(input, Selection::default()),
        Err(Error::Selection(_))
    ));
    let edited = Input {
        data: "[公司A]已修改".as_bytes(),
        ..input
    };
    assert!(matches!(
        p.doc_preview_restore(edited, Selection::default()),
        Err(Error::Selection(_))
    ));
    for (batch, name) in [(old.batch, a), (new.batch, b)] {
        let restored = p
            .doc_preview_restore(
                input,
                Selection {
                    batch: Some(batch),
                    file: None,
                },
            )
            .unwrap();
        assert_eq!(restored.data, name.as_bytes());
    }
}
