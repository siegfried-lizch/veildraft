# VeilDraft 中文实体识别数据与模型来源

The two INT8 checkpoints are fine-tuned derivatives of HFL encoders. No source documents or teacher responses are distributed.

## 底座和变更

[HFL Base](https://huggingface.co/hfl/chinese-roberta-wwm-ext/tree/5c58d0b8ec1d9014354d691c538661bf00bfdb44) 和 [HFL Large](https://huggingface.co/hfl/chinese-roberta-wwm-ext-large/tree/a25cc9e05974bd9687e528edd516f2cfdb3f5db9) 的固定版本模型卡均标明 Apache-2.0。分别使用原始 12 层与 24 层编码器及共用分词器。VeilDraft 加入自编的 13 标签 BIO 分类头，微调、量化感知训练并导出静态窗 128 的 INT8 ONNX 图。以下为底座输入的 SHA-256。

~~~text
61609babfbada201546297d62f7f3a642d8fd2f1cefec5571c6cbd1e2e2132d9  base-roberta/config.json
1ded5a5a1c7841dee6e47942f7b5bf2bcf6f73ff19197580f852f7f638f86b35  base-roberta/pytorch_model.bin
53ff61207898738bbdc000f38abebef01041c8d23b6270c11855fc692d0a3ad6  base-roberta/tokenizer.json
53d086daf0ccdddbeb78f8798f34c685a3c48089fa21ec61300527f083fa2563  large-roberta/config.json
4ac62d49144d770c5ca9a5d1d3039c4995665a080febe63198189857c6bd11cd  large-roberta/pytorch_model.bin
53ff61207898738bbdc000f38abebef01041c8d23b6270c11855fc692d0a3ad6  large-roberta/tokenizer.json
37e3c3d8d583fa43b699166ecc69944f1c0508290d47dc54bb640425b5900531  large-roberta/README.md
~~~

## 训练和评测边界

五类公开办公材料经换名和独立标注，先导 240 段经人工规则修补，后续标注使用 deepseek-flash 与 qwen3.5-397b-a17b，分歧交由 glm-5.2 仲裁。排除 8 段无法核验的记录。13,792 段中训练占 11,993 段，开发占 1,300 段，独立评测留出 499 段。另加本项目自编稀缺样例 2,304 条和日常办公样例 1,200 条，每轮共 15,497 条。公开合成评测集不用于训练。

下列 SHA-256 标识训练数据和分区，便于核对版本。原始文档、标注响应及训练材料不随项目再分发。Apache-2.0 适用于项目代码、自编合成样例及本项目发布的衍生模型，不对外部文档重新授权。

~~~text
2901f140111f1d643185f2acedec7ac8c614b2672479e877e6b10fabadc0b6cf  公开材料首批复核结果
4ecfa4bce6a1336beb550ccaba5d5459c37f894ce1dee77969d0a6a576f4ed6a  先导标注（240 段）
411f084fca37b787b046f5017b465c4c8f7075c74676f9a8f15a06cebf513351  后续教师标注（7560 段）
5501c0f8f6e3e8f6516e2e3cc3a2506b68391fa585abbf38bf3db480daf25ddc  排除记录
548f21ec3068f5830fe13b751a0a4e257adfc33845fead45516201f64e5d5ae5  数据分区清单
6f8067ff90cf1b66f6f9e9307ed06ce16b6114e869d2a27ee01cbf2280c8995f  合成稀缺题
e882f305449cab4297cae40c463258fae8b1ad248c3723ca1c2c1d4be45e9c71  合成办公语篇
~~~

## 区划、词表和公开合成评测

[地区表](crates/veildraft-core/src/ner/regions.txt)只存级别、行政区划名称事实和自生成简称。源数据为国家统计局 2023 年统计用区划代码公开快照（截至 2023-06-30）。参考[国家统计局区划编制规则](https://www.stats.gov.cn/sj/tjbz/gjtjbz/202302/t20230213_1902741.html)与[年度数据](https://www.stats.gov.cn/english/Statisticaldata/annualdata/)。原逐级查询已停更，构建时从 [modood 公开历史镜像](https://github.com/modood/Administrative-divisions-of-China)的 dist 目录取得 provinces.csv、cities.csv、areas.csv，镜像声明 [WTFPL](https://github.com/modood/Administrative-divisions-of-China/blob/master/LICENSE)。未取用第三方程序、地图、坐标、商业库或下级村镇资料。运行时只读内嵌词表，无下载和更新请求。

只保留省、市、区县三级名称，去除占位记录，生成多字简称。办公常用词、人名排除词及测试语句由本项目编写。合成样例只用于回归。下列摘要相对源码根目录。

~~~text
33af548700a857562014617573d2d9b05ca403b3efb370f1980b943bfe119ab3  crates/veildraft-core/src/ner/regions.txt
555285c91b0f4bfe0c9fc1309b837133e7906c38eebb898b6876c16f841dd98f  crates/veildraft-core/src/ner/common_terms.txt
50c13871159f688682efb51201565227b241a576c333e773dacd333a001e81d3  crates/veildraft-ner/src/non_person.txt
5411cd185a9daef1ab1165e5fb20beab8bd52c6fa7c0eac332f047518ced046d  fixtures/eval/synthetic.jsonl
9ae72f21398bf0a761e298bb62041b752fc95f6ebaae015d3980c48252f81318  fixtures/eval/e1.jsonl
088077870c7b0b0b11e3fb0950bcf79d9e80ea3489beca558dddf67d46e5bd53  fixtures/eval/common.txt
~~~

## 发行组件

[Microsoft ONNX Runtime 1.23.2 CPU](https://pypi.org/project/onnxruntime/1.23.2/#files) 使用 MIT 许可。动态库取自 CPython 3.12 的 Windows x64 与 macOS arm64 发行文件，平台许可与第三方声明仅换行符不同。随包保留上游许可及声明。Rust 的 [ort](https://github.com/pykeio/ort) 选择 Apache-2.0，[tokenizers](https://github.com/huggingface/tokenizers) 使用 Apache-2.0。完整声明见源码根目录 THIRD_PARTY_NOTICES。

以下 SHA-256 相对构建输入目录 ner。LICENSE 与 ThirdPartyNotices.txt 是运行库原件，随桌面包以 ONNXRuntime- 为前缀。模型独立发行包根目录中的 LICENSE 为 Apache-2.0。权重和分词器保持原始导出字节，清单补充公开名称。

~~~text
462ea8e85b881b26388c595f96b1b9b39e57565aa4725fe29136695c1ead179f  onnxruntime.dll
c250d6278f0b47a6439fb7592b08b58a55eb9f535aa49a1db63211c3f982b674  LICENSE
e00f828e0a33de591a355ae6606d2625f5758da7d2c844db7821c9dd3e3647b6  ThirdPartyNotices.txt
92500010659b052368797e30c1841956b0efd699a8061ef8b3b25f27449c86e7  libonnxruntime.1.23.2.dylib
b4a11e3e4ae1e5feafe68e2c71b567f0ee7d95d2b867af19c6ef17bac8c21c04  base-int8/int8.onnx
53ff61207898738bbdc000f38abebef01041c8d23b6270c11855fc692d0a3ad6  base-int8/tokenizer.json
bdf7e0c690e4b85ef24fe8ccc837d8477d8d3e524485cb2952de2ac49d47759d  base-int8/manifest.json
4af065686237d44b4bd046f32e06eea533c9e300c604b80706a4501369ff6f95  large-int8/int8.onnx
53ff61207898738bbdc000f38abebef01041c8d23b6270c11855fc692d0a3ad6  large-int8/tokenizer.json
a2580409cbea92ce439fe9b5f021a5cadd56b932f4352ce138ecf2df68762c74  large-int8/manifest.json
~~~
