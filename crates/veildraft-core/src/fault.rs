#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error, serde::Serialize)]
pub enum RiskKind {
    #[error("纯图 PDF 不能还原，请使用提取的文字稿")]
    RasterRestore,
    #[error("请确认 PDF 中的图片不含敏感信息，或改用文字提取")]
    PdfImage,
    #[error("演示文稿含内嵌 Excel 工作簿，请选择联动脱敏、移除或排除文件")]
    Workbook,
    #[error("无法安全清理演示文稿属性")]
    PresentationProperties,
    #[error("图表含独立数据或外部引用，请先移除图表数据源")]
    ChartSource,
    #[error("演示文稿仍含缩略图")]
    Thumbnail,
    #[error("演示文稿仍含文档属性")]
    Properties,
    #[error("演示文稿仍含批注作者或图表数据")]
    ChartCache,
    #[error("不支持改写含 CDATA 的正文")]
    Cdata,
    #[error("公式内容不支持，不能改写")]
    Formula,
    #[error("表名涉及公式引用，不能安全改名")]
    SheetFormula,
    #[error("透视表未使用本地工作表，无法安全刷新")]
    PivotSource,
    #[error("外部文件链接，请先断开链接")]
    ExternalLink,
    #[error("检测到外部数据源，请先断开链接")]
    ExternalData,
    #[error("数字签名文档不能安全改写")]
    Signature,
    #[error("请确认保留或移除全部图片")]
    Images,
    #[error("内嵌附件")]
    Embedded,
    #[error("请选择修订和批注处理方式")]
    Revisions,
    #[error("金额列不存在或没有常量数值")]
    AmountColumn,
    #[error("内嵌文件")]
    EmbeddedFile,
    #[error("未支持的二进制部件")]
    Binary,
    #[error("仍含外部引用、附件或旧缓存")]
    CachedData,
    #[error("外部关系未清理")]
    ExternalRelation,
    #[error("残留的文档关系引用")]
    DanglingRelation,
    #[error("文字坐标异常，不能安全涂黑")]
    Coordinates,
    #[error("CSV 单元格过多，请分拆表格")]
    CsvLimit,
    #[error("CSV 各行列数不一致")]
    CsvWidth,
    #[error("CSV 单元格可能触发公式，请先转为安全文本")]
    CsvFormula,
    #[error("CSV 金额列表头过长，无法确认单位")]
    CsvHeader,
    #[error("请使用 CSV!B 等列名选择含金额的列")]
    CsvColumn,
}
impl RiskKind {
    pub fn action(self) -> &'static str {
        match self {
            Self::RasterRestore => "选择提取文字稿",
            Self::PdfImage => "核对原件并另存，或排除此文件",
            Self::Workbook => "选择联动或移除内嵌表格",
            Self::PresentationProperties => "核对原件并另存，或排除此文件",
            Self::ChartSource => "核对原件并另存，或排除此文件",
            Self::Thumbnail => "核对原件并另存，或排除此文件",
            Self::Properties => "核对原件并另存，或排除此文件",
            Self::ChartCache => "核对原件并另存，或排除此文件",
            Self::Cdata => "核对原件并另存，或排除此文件",
            Self::Formula => "核对原件并另存，或排除此文件",
            Self::SheetFormula => "取消表名替换",
            Self::PivotSource => "核对原件并另存，或排除此文件",
            Self::ExternalLink => "核对原件并另存，或排除此文件",
            Self::ExternalData => "核对原件并另存，或排除此文件",
            Self::Signature => "核对原件并另存，或排除此文件",
            Self::Images => "选择保留或移除图片",
            Self::Embedded => "移除内嵌附件或排除此文件",
            Self::Revisions => "选择修订处置方式",
            Self::AmountColumn => "重新选择金额列",
            Self::EmbeddedFile => "核对原件并另存，或排除此文件",
            Self::Binary => "核对原件并另存，或排除此文件",
            Self::CachedData => "核对原件并另存，或排除此文件",
            Self::ExternalRelation => "核对原件并另存，或排除此文件",
            Self::DanglingRelation => "核对原件并另存，或排除此文件",
            Self::Coordinates => "改用文字提取",
            Self::CsvLimit => "核对原件并另存，或排除此文件",
            Self::CsvWidth => "核对原件并另存，或排除此文件",
            Self::CsvFormula => "核对原件并另存，或排除此文件",
            Self::CsvHeader => "核对原件并另存，或排除此文件",
            Self::CsvColumn => "核对原件并另存，或排除此文件",
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error, serde::Serialize)]
pub enum ConflictKind {
    #[error("黑白名单重复或相互矛盾")]
    Rules,
    #[error("全局黑名单词必须替换")]
    Mandatory,
    #[error("词条已有归属")]
    Duplicate,
    #[error("简称关联了不同主体")]
    Alias,
    #[error("批次标识或系数重复")]
    Batch,
    #[error("原文中已有脱敏代号")]
    Literal,
    #[error("项目与映射本不匹配")]
    VaultIdentity,
    #[error("备份版本不一致")]
    History,
    #[error("金额代号或位置冲突")]
    AmountTag,
    #[error("金额往返核对失败")]
    AmountRoundtrip,
    #[error("替换区间不一致")]
    Overlap,
    #[error("替换与保留选择冲突")]
    Selection,
    #[error("重复选择了同一文件")]
    DuplicateFile,
    #[error("匿名表名已被占用")]
    SheetName,
    #[error("涂黑范围无法核对")]
    Coordinates,
}
impl ConflictKind {
    pub fn action(self) -> &'static str {
        match self {
            Self::Rules => "核对全局词表",
            Self::Mandatory => "移除排除项，或在全局词表中调整",
            Self::Duplicate => "选择已有实体或修改词条",
            Self::Alias => "核对简称归属后改词或合并",
            Self::Batch => "核对批次后重新选择",
            Self::Literal => "请转到还原或修改原文代号",
            Self::VaultIdentity => "重新打开对应项目",
            Self::History => "重新打开项目并核对备份",
            Self::AmountTag => "核对原件并另存，或排除此文件",
            Self::AmountRoundtrip => "改用遮罩或核对原文金额",
            Self::Overlap => "核对原件并另存，或排除此文件",
            Self::Selection => "回到摘要重新勾选",
            Self::DuplicateFile => "移除重复文件",
            Self::SheetName => "取消表名替换或修改表名",
            Self::Coordinates => "改用文字提取",
        }
    }
}

#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConflictDetail {
    pub alias: String,
    pub existing_full: String,
    pub incoming_full: String,
}
impl crate::Error {
    pub fn conflict(kind: ConflictKind) -> Self {
        Self::Conflict { kind, detail: None }
    }
}
pub(crate) fn ambiguous(alias: &str, existing: &str, incoming: &str) -> crate::Error {
    crate::Error::Conflict {
        kind: ConflictKind::Alias,
        detail: Some(Box::new(ConflictDetail {
            alias: alias.into(),
            existing_full: existing.into(),
            incoming_full: incoming.into(),
        })),
    }
}
