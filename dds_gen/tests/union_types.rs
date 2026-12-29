use std::path::Path;
use syn::File;

#[test]
fn union_types() {
    let idl_file = Path::new("tests/union_types.idl");

    let expected = syn::parse2::<File>(
        r#"
            #[derive(::core::fmt::Debug, ::core::clone::Clone, ::dust_dds::infrastructure::type_support::DdsType)]
            #[allow(non_camel_case_types)]
            #[dust_dds(switch(u8))]
            pub enum TestUnion {
                #[dust_dds(case = 10, )]
                x(u8),
                #[dust_dds(case = 20, case = 25, case = 30, )]
                y(i32),
                #[dust_dds(case = 50, default, case = 60, )]
                z(i64),
            }

            #[derive(::core::fmt::Debug, ::core::clone::Clone, ::dust_dds::infrastructure::type_support::DdsType)]
            #[allow(non_camel_case_types)]
            #[dust_dds(switch(u8), extensibility = "final")]
            pub enum FinalUnion {
                #[dust_dds(case = 0, )]
            	x(u8),
                #[dust_dds(case = 1, )]
            	y(u8),
                #[dust_dds(case = 2, )]
            	z(u8),
            }

            #[derive(::core::fmt::Debug, ::core::clone::Clone, ::dust_dds::infrastructure::type_support::DdsType)]
            #[allow(non_camel_case_types)]
            #[dust_dds(switch(u8), extensibility = "appendable")]
            pub enum AppendableUnion {
                #[dust_dds(case = 0, )]
                x(u8),
                #[dust_dds(case = 1, )]
                y(u8),
                #[dust_dds(case = 2, )]
                z(u8),
            }

            #[derive(::core::fmt::Debug, ::core::clone::Clone, ::dust_dds::infrastructure::type_support::DdsType)]
            #[allow(non_camel_case_types)]
            #[dust_dds(switch(u8), extensibility = "mutable")]
            pub enum MutableUnion {
                #[dust_dds(case = 0, )]
            	x(u8),
                #[dust_dds(case = 1, )]
            	y(u8),
                #[dust_dds(case = 2, )]
            	z(u8),
            }

            #[derive(::core::fmt::Debug, ::core::clone::Clone, ::dust_dds::infrastructure::type_support::DdsType)]
            pub enum ShadowKind { ONE, TWO, }
            pub mod shadow {
                pub type ShadowKind = i32;
                #[derive(::core::fmt::Debug, ::core::clone::Clone, ::dust_dds::infrastructure::type_support::DdsType)]
                #[allow(non_camel_case_types)]
                #[dust_dds(switch(ShadowKind), name = "shadow::Number")]
                pub enum Number { #[dust_dds(case = 1,)] value(i32), }
            }
            pub mod types {
                #[derive(::core::fmt::Debug, ::core::clone::Clone, ::dust_dds::infrastructure::type_support::DdsType)]
                #[dust_dds(name = "types::Kind")]
                pub enum Kind { FIRST, SECOND, THIRD, }
            }
            pub mod consumer {
                #[derive(::core::fmt::Debug, ::core::clone::Clone, ::dust_dds::infrastructure::type_support::DdsType)]
                #[allow(non_camel_case_types)]
                #[dust_dds(switch(super::types::Kind), name = "consumer::Value")]
                pub enum Value {
                    #[dust_dds(case = super::types::Kind::FIRST,)] first(i32),
                    #[dust_dds(case = super::types::Kind::SECOND,)] second(i32),
                    #[dust_dds(case = super::types::Kind::THIRD,)] third(i32),
                }
                #[derive(::core::fmt::Debug, ::core::clone::Clone, ::dust_dds::infrastructure::type_support::DdsType)]
                #[dust_dds(name = "consumer::LocalKind")]
                pub enum LocalKind { ALPHA, BETA, }
                #[derive(::core::fmt::Debug, ::core::clone::Clone, ::dust_dds::infrastructure::type_support::DdsType)]
                #[allow(non_camel_case_types)]
                #[dust_dds(switch(super::consumer::LocalKind), name = "consumer::LocalValue")]
                pub enum LocalValue {
                    #[dust_dds(case = super::consumer::LocalKind::ALPHA,)] alpha(i32),
                    #[dust_dds(case = super::consumer::LocalKind::BETA,)] beta(i32),
                }
                pub type KindAlias = LocalKind;
                pub const SELECT: super::consumer::LocalKind = super::consumer::LocalKind::ALPHA;
                #[derive(::core::fmt::Debug, ::core::clone::Clone, ::dust_dds::infrastructure::type_support::DdsType)]
                #[allow(non_camel_case_types)]
                #[dust_dds(switch(super::consumer::LocalKind), name = "consumer::AliasedValue")]
                pub enum AliasedValue {
                    #[dust_dds(case = super::consumer::LocalKind::ALPHA,)] alpha(i32),
                    #[dust_dds(case = super::consumer::LocalKind::BETA, default,)] other(i32),
                }
                #[derive(::core::fmt::Debug, ::core::clone::Clone, ::dust_dds::infrastructure::type_support::DdsType)]
                #[allow(non_camel_case_types)]
                #[dust_dds(switch(super::consumer::LocalKind), name = "consumer::MultipleLabels")]
                pub enum MultipleLabels {
                    #[dust_dds(case = super::consumer::LocalKind::ALPHA, case = super::consumer::LocalKind::BETA,)] both(i32),
                }
            }
            "#
        .parse()
        .unwrap(),
    )
    .unwrap();

    let result = syn::parse2::<File>(
        dust_dds_gen::compile_idl(idl_file)
            .unwrap()
            .parse()
            .unwrap(),
    )
    .unwrap();

    assert_eq!(result, expected);
}
