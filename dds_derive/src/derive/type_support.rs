use crate::derive::{
    attributes::{
        BitBound, Extensibility, TryConstructKind, get_enum_variant_attributes,
        get_enumerated_type_attributes, get_struct_attributes, get_structure_member_attributes,
        get_union_type_attributes, get_union_variant_attributes,
    },
    enum_support::read_enum_variant_discriminant_mapping,
};
use proc_macro2::TokenStream;
use quote::quote;
use syn::{DataEnum, DeriveInput, Fields, Index, Result, parse_quote, spanned::Spanned};

pub fn expand_type_support(input: &DeriveInput) -> Result<TokenStream> {
    let ident = &input.ident;
    let (impl_generics, type_generics, where_clause) = input.generics.split_for_impl();
    let (get_type_quote, create_dynamic_sample_quote, create_sample_quote) = match &input.data {
        syn::Data::Struct(xtypes_struct) => {
            // Get the type declaration attributes as defined in Table 21 – IDL Built-in Annotations Usage of the XTypes standard
            let r#struct = get_struct_attributes(input)?;
            let type_name = r#struct.name.as_str();
            let extensibility_kind = match r#struct.extensibility {
                Extensibility::Final => {
                    quote! {dust_dds::xtypes::dynamic_type::ExtensibilityKind::Final}
                }
                Extensibility::Appendable => {
                    quote! {dust_dds::xtypes::dynamic_type::ExtensibilityKind::Appendable}
                }
                Extensibility::Mutable => {
                    quote! {dust_dds::xtypes::dynamic_type::ExtensibilityKind::Mutable}
                }
            };
            let is_nested = r#struct.is_nested;
            let base_type = match &r#struct.base_type {
                Some(t) => quote! {Some(<#t as dust_dds::xtypes::type_support::Type>::TYPE)},
                None => quote! {None},
            };
            let is_autoid_hash = r#struct.is_autoid_hash;

            let struct_descriptor = quote! {
                &dust_dds::xtypes::dynamic_type::TypeDescriptor {
                    kind: dust_dds::xtypes::dynamic_type::TypeKind::STRUCTURE,
                    name: #type_name,
                    base_type: #base_type,
                    discriminator_type: None,
                    bound: &[],
                    element_type: None,
                    key_element_type: None,
                    extensibility_kind: #extensibility_kind,
                    is_nested: #is_nested,
                    is_autoid_hash: #is_autoid_hash,
                }
            };

            let mut member_list = Vec::new();
            let mut member_sample_seq = Vec::new();
            let mut member_dynamic_sample_seq = Vec::new();

            let has_base_type = r#struct.base_type.is_some();
            let mut found_parent = false;
            let mut direct_member_index = 0u32;
            let mut next_auto_id = 0;

            for member in xtypes_struct.fields.iter() {
                if has_base_type
                    && member
                        .ident
                        .as_ref()
                        .map(|i| i == "parent")
                        .unwrap_or(false)
                {
                    found_parent = true;
                    let base_type_ty = r#struct.base_type.as_ref().unwrap();
                    member_sample_seq.push(quote! {
                        parent: <#base_type_ty as dust_dds::xtypes::type_support::TypeSupport>::create_sample(src)?,
                    });
                    member_dynamic_sample_seq.push(quote! {
                        data.extend(self.parent.create_dynamic_sample());
                    });
                    continue;
                }

                let struct_member_attributes =
                    get_structure_member_attributes(member, direct_member_index)?;

                if struct_member_attributes.non_serialized {
                    let member_type = &member.ty;
                    let member_default_value = struct_member_attributes
                        .default_value
                        .map(|x| quote! {#x})
                        .unwrap_or(quote! { <#member_type as ::core::default::Default>::default()});
                    match &member.ident {
                        Some(member_ident) => {
                            member_sample_seq.push(quote! {
                                #member_ident: #member_default_value,
                            });
                        }
                        None => {
                            member_sample_seq.push(quote! {
                                #member_default_value,
                            });
                        }
                    }
                    continue;
                }

                let index = direct_member_index;
                direct_member_index += 1;

                let member_name = struct_member_attributes.name;

                let member_id = if let Some(ref hashid_name) = struct_member_attributes.hashid {
                    let target = if hashid_name.is_empty() {
                        &member_name
                    } else {
                        hashid_name
                    };
                    let member_hash = <[u8; 16]>::from(md5::compute(target.as_bytes()));
                    let member_hash_int = u32::from_le_bytes([
                        member_hash[0],
                        member_hash[1],
                        member_hash[2],
                        member_hash[3],
                    ]) & 0x0FFF_FFFF;
                    syn::parse_str(&member_hash_int.to_string())?
                } else if r#struct.is_autoid_hash {
                    let member_hash = <[u8; 16]>::from(md5::compute(member_name.as_bytes()));
                    let member_hash_int = u32::from_le_bytes([
                        member_hash[0],
                        member_hash[1],
                        member_hash[2],
                        member_hash[3],
                    ]) & 0x0FFF_FFFF;
                    syn::parse_str(&member_hash_int.to_string())?
                } else {
                    match r#struct.extensibility {
                        Extensibility::Final | Extensibility::Appendable => {
                            if let Some(t) = &r#struct.base_type {
                                syn::parse_quote! { <#t as dust_dds::xtypes::type_support::Type>::TYPE.next_member_id() + #index }
                            } else {
                                syn::parse_str(&index.to_string())?
                            }
                        }
                        Extensibility::Mutable => {
                            if let Some(provided_id) = struct_member_attributes.id {
                                provided_id
                            } else if let Some(t) = &r#struct.base_type {
                                syn::parse_quote! { <#t as dust_dds::xtypes::type_support::Type>::TYPE.next_member_id() + #index }
                            } else {
                                syn::parse_str(&next_auto_id.to_string())?
                            }
                        }
                    }
                };

                if struct_member_attributes.hashid.is_none() && !r#struct.is_autoid_hash {
                    if let syn::Expr::Lit(syn::ExprLit {
                        lit: syn::Lit::Int(lit_int),
                        ..
                    }) = &member_id
                    {
                        next_auto_id = lit_int.base10_parse::<u32>()? + 1;
                    }
                }

                let member_type = &member.ty;
                let is_key = struct_member_attributes.key;
                let is_optional = struct_member_attributes.optional;
                let is_external = struct_member_attributes.external;
                let default_value = struct_member_attributes.default_value.map(|x| quote! {#x});
                let try_construct = match struct_member_attributes.try_construct {
                    TryConstructKind::Discard => {
                        quote! { dust_dds::xtypes::dynamic_type::TryConstructKind::Discard}
                    }
                    TryConstructKind::UseDefault => {
                        quote! { dust_dds::xtypes::dynamic_type::TryConstructKind::UseDefault}
                    }
                    TryConstructKind::Trim => {
                        quote! { dust_dds::xtypes::dynamic_type::TryConstructKind::Trim}
                    }
                };

                let member_dynamic_type = if is_external {
                    let inner_type = if let syn::Type::Path(type_path) = member_type {
                        if let Some(segment) = type_path.path.segments.last() {
                            if segment.ident == "Box" {
                                if let syn::PathArguments::AngleBracketed(args) = &segment.arguments
                                {
                                    if args.args.len() == 1 {
                                        if let syn::GenericArgument::Type(inner_type) =
                                            &args.args[0]
                                        {
                                            Some(inner_type)
                                        } else {
                                            None
                                        }
                                    } else {
                                        None
                                    }
                                } else {
                                    None
                                }
                            } else {
                                None
                            }
                        } else {
                            None
                        }
                    } else {
                        None
                    };

                    let inner_type = inner_type.ok_or_else(|| {
                        syn::Error::new(
                            member_type.span(),
                            "#[dust_dds(external)] is only supported on Box<T> types",
                        )
                    })?;

                    let member_type_name = quote::quote!(#inner_type).to_string().replace(" ", "");

                    quote! {
                        dust_dds::xtypes::dynamic_type::DynamicType {
                            descriptor: &dust_dds::xtypes::dynamic_type::TypeDescriptor {
                                kind: dust_dds::xtypes::dynamic_type::TypeKind::NONE,
                                name: #member_type_name,
                                base_type: None,
                                discriminator_type: None,
                                bound: &[],
                                element_type: None,
                                key_element_type: None,
                                extensibility_kind: dust_dds::xtypes::dynamic_type::ExtensibilityKind::Final,
                                is_nested: false,
                                is_autoid_hash: false,
                            },
                            member_list: &[]
                        }
                    }
                } else {
                    quote! { <#member_type as dust_dds::xtypes::type_support::Type>::TYPE}
                };

                member_list.push(quote! {
                     dust_dds::xtypes::dynamic_type::DynamicTypeMember {
                        descriptor: dust_dds::xtypes::dynamic_type::MemberDescriptor {
                            name: #member_name,
                            id: #member_id,
                            r#type: #member_dynamic_type,
                            default_value: None,
                            index: #index as u32,
                            try_construct_kind: #try_construct,
                            label: &[],
                            is_key: #is_key,
                            is_optional: #is_optional,
                            is_must_understand: #is_key,
                            is_shared: false,
                            is_default_label: false,
                            is_external: #is_external,
                        }
                    }
                });

                let member_type = &member.ty;
                let member_default_value = default_value
                    .unwrap_or(quote! { <#member_type as ::core::default::Default>::default()});
                match &member.ident {
                    Some(member_ident) => {
                        if is_optional {
                            member_sample_seq.push(quote! {
                                    #member_ident: src.remove_value(#member_id).ok().map_or(
                                        Some(#member_default_value),
                                        |x| dust_dds::xtypes::data_storage::DataStorageMapping::try_from_storage(x).ok()
                                    )?,
                                });

                            member_dynamic_sample_seq
                                    .push(quote! {
                                        if self.#member_ident != #member_default_value {
                                            data.set_value(#member_id, dust_dds::xtypes::data_storage::DataStorageMapping::into_storage(self.#member_ident));
                                        }
                                    });
                        } else {
                            member_sample_seq.push(
                                    if matches!(struct_member_attributes.try_construct, TryConstructKind::UseDefault) {
                                        quote! {
                                            #member_ident: src.remove_value(#member_id).ok().map_or(
                                                #member_default_value,
                                                |x| dust_dds::xtypes::data_storage::DataStorageMapping::try_from_storage(x).unwrap_or(#member_default_value)
                                            ),
                                        }
                                    } else {
                                        quote! {
                                            #member_ident: dust_dds::xtypes::data_storage::DataStorageMapping::try_from_storage(src.remove_value(#member_id).ok()?).ok()?,
                                        }
                                    }
                                    );

                            member_dynamic_sample_seq
                                    .push(quote! {data.set_value(#member_id, dust_dds::xtypes::data_storage::DataStorageMapping::into_storage(self.#member_ident));});
                        }
                    }
                    None => {
                        let tuple_index = Index::from(index as usize);
                        // In Mutable structs every member is optional even when not explicitly marked as such
                        if r#struct.extensibility == Extensibility::Mutable || is_optional {
                            member_sample_seq.push(quote! {
                                    src.remove_value(#member_id).ok().map_or(
                                        Some(#member_default_value),
                                        |x| dust_dds::xtypes::data_storage::DataStorageMapping::try_from_storage(x).ok()
                                    )?,
                                });
                            member_dynamic_sample_seq.push(quote! {
                                    if self.#tuple_index != #member_default_value {
                                        data.set_value(#member_id, dust_dds::xtypes::data_storage::DataStorageMapping::into_storage(self.#tuple_index));
                                    }
                                })
                        } else {
                            member_sample_seq.push(
                                    if matches!(struct_member_attributes.try_construct, TryConstructKind::UseDefault) {
                                        quote! {
                                            src.remove_value(#member_id).ok().map_or(
                                                #member_default_value,
                                                |x| dust_dds::xtypes::data_storage::DataStorageMapping::try_from_storage(x).unwrap_or(#member_default_value)
                                            ),
                                        }
                                    } else {
                                        quote! { dust_dds::xtypes::data_storage::DataStorageMapping::try_from_storage(src.remove_value(#member_id).ok()?).ok()?,}
                                    }
                                );

                            member_dynamic_sample_seq.push(quote! {
                                    data.set_value(#member_id, dust_dds::xtypes::data_storage::DataStorageMapping::into_storage(self.#tuple_index));
                                })
                        }
                    }
                }
            }

            if has_base_type && !found_parent {
                return Err(syn::Error::new(
                    input.span(),
                    "Types with a base_type must have a 'parent' field representing the base type",
                ));
            }

            let is_tuple = match xtypes_struct.fields.iter().next() {
                Some(s) => s.ident.is_none(),
                None => false,
            };

            let get_type_quote = quote! {
                const TYPE: dust_dds::xtypes::dynamic_type::DynamicType<'static> =
                    dust_dds::xtypes::dynamic_type::DynamicType {
                        descriptor: #struct_descriptor,
                        member_list: &[#(#member_list,)*]
                    };
            };

            let create_dynamic_sample_quote = quote! {
                #(#member_dynamic_sample_seq)*
            };
            let create_sample_quote = if is_tuple {
                quote! {
                    Some(Self(#(#member_sample_seq)*))
                }
            } else {
                quote! {
                    Some(Self{#(#member_sample_seq)*})
                }
            };
            Ok((
                get_type_quote,
                create_dynamic_sample_quote,
                create_sample_quote,
            ))
        }
        // Separate between Unions and Enumeration which are both
        // mapped as Rust enum types
        syn::Data::Enum(xtypes_union) if is_enum_xtypes_union(xtypes_union) => {
            let union_attributes = get_union_type_attributes(input)?;
            let discriminator_type = union_attributes.discriminator_type;
            let type_name = union_attributes.name.as_str();
            let extensibility_kind = match union_attributes.extensibility {
                Extensibility::Final => {
                    quote! {dust_dds::xtypes::dynamic_type::ExtensibilityKind::Final}
                }
                Extensibility::Appendable => {
                    quote! {dust_dds::xtypes::dynamic_type::ExtensibilityKind::Appendable}
                }
                Extensibility::Mutable => {
                    quote! {dust_dds::xtypes::dynamic_type::ExtensibilityKind::Mutable}
                }
            };
            let is_nested = union_attributes.is_nested;
            if xtypes_union.variants.len() >= u32::MAX as usize {
                return Err(syn::Error::new(
                    input.span(),
                    "Union can hold at most `u32::MAX + 1` variants",
                ));
            }

            let union_descriptor = quote! {
                &dust_dds::xtypes::dynamic_type::TypeDescriptor {
                    kind: dust_dds::xtypes::dynamic_type::TypeKind::UNION,
                    name: #type_name,
                    base_type: None,
                    discriminator_type: ::core::option::Option::Some(<#discriminator_type as ::dust_dds::xtypes::type_support::Type>::TYPE),
                    bound: &[],
                    element_type: None,
                    key_element_type: None,
                    extensibility_kind: #extensibility_kind,
                    is_nested: #is_nested,
                    is_autoid_hash: false,
                }
            };

            let is_key = union_attributes.is_discriminator_key;
            let mut variant_list: Vec<TokenStream> = vec![quote! {
                 dust_dds::xtypes::dynamic_type::DynamicTypeMember {
                    descriptor: dust_dds::xtypes::dynamic_type::MemberDescriptor {
                        name: "discriminator",
                        id: 0u32,
                        r#type: <#discriminator_type as dust_dds::xtypes::type_support::Type>::TYPE,
                        default_value: None,
                        index: 0u32,
                        try_construct_kind: dust_dds::xtypes::dynamic_type::TryConstructKind::Discard,
                        label: &[],
                        is_key: #is_key,
                        is_optional: false,
                        is_must_understand: true,
                        is_shared: false,
                        is_default_label: false,
                        is_external: false,
                    }
                }
            }];
            let mut has_default = false;
            let mut variant_sample_seq = Vec::new();
            let mut variant_dynamic_sample_seq = Vec::new();

            for (variant_index, variant) in xtypes_union.variants.iter().enumerate() {
                let variant_attributes = get_union_variant_attributes(variant)?;
                let variant_index_unsuffixed = syn::Index::from(variant_index + 1);
                let is_default_label = variant_attributes.is_default;

                if !has_default && variant_attributes.is_default {
                    has_default = true;
                }
                let case_list = if variant_attributes.case.is_empty() {
                    vec![parse_quote!(#variant_index_unsuffixed)]
                } else {
                    variant_attributes.case
                };
                let first_discriminator = case_list[0].clone();
                let variant_ident = &variant.ident;
                let variant_name = variant_attributes.name;

                match &variant.fields {
                    // If there is a single field we handle this as the single type wrapper which is the most common case
                    Fields::Named(fields_named) if fields_named.named.len() == 1 => {
                        let variant_field_name =
                            fields_named.named[0].ident.as_ref().ok_or(syn::Error::new(
                                fields_named.span(),
                                "Field of named variant must have defined name",
                            ))?;
                        let variant_ty = &fields_named.named[0].ty;

                        variant_list.push(quote!{ dust_dds::xtypes::dynamic_type::DynamicTypeMember {
                            descriptor: dust_dds::xtypes::dynamic_type::MemberDescriptor {
                                name: #variant_name,
                                id: #variant_index_unsuffixed as u32,
                                r#type: <#variant_ty as dust_dds::xtypes::type_support::Type>::TYPE,
                                default_value: None,
                                index: #variant_index_unsuffixed as u32,
                                try_construct_kind: dust_dds::xtypes::dynamic_type::TryConstructKind::Discard,
                                label: &[#(#case_list as i32,)*],
                                is_key: false,
                                is_optional: false,
                                is_must_understand: false,
                                is_shared: false,
                                is_default_label: #is_default_label,
                                is_external: false,
                            }
                        }
                        });
                        let variant_sample = quote! {
                            Self::#variant_ident {#variant_field_name: <#variant_ty as ::dust_dds::xtypes::data_storage::DataStorageMapping>::try_from_storage(
                              src.remove_value(#variant_index_unsuffixed as u32).ok()?
                            ).ok()?},
                        };

                        variant_sample_seq.push((
                            variant_attributes.is_default,
                            if variant_attributes.is_default {
                                quote! {_ => #variant_sample}
                            } else {
                                quote! {#(#case_list)|* => #variant_sample}
                            },
                        ));
                        variant_dynamic_sample_seq
                            .push(quote! {Self::#variant_ident {#variant_field_name} => {
                                data.set_value(0, <#discriminator_type as ::dust_dds::xtypes::data_storage::DataStorageMapping>::into_storage(#first_discriminator));
                                data.set_value(#variant_index_unsuffixed as u32, ::dust_dds::xtypes::data_storage::DataStorageMapping::into_storage(#variant_field_name));
                            }});
                    }
                    Fields::Unnamed(fields_unnamed) if fields_unnamed.unnamed.len() == 1 => {
                        let variant_ty = &fields_unnamed.unnamed[0].ty;

                        variant_list.push(quote!{ dust_dds::xtypes::dynamic_type::DynamicTypeMember {
                            descriptor: dust_dds::xtypes::dynamic_type::MemberDescriptor {
                                name: #variant_name,
                                id: #variant_index_unsuffixed as u32,
                                r#type: <#variant_ty as dust_dds::xtypes::type_support::Type>::TYPE,
                                default_value: None,
                                index: #variant_index_unsuffixed as u32,
                                try_construct_kind: dust_dds::xtypes::dynamic_type::TryConstructKind::Discard,
                                label: &[#(#case_list as i32,)*],
                                is_key: false,
                                is_optional: false,
                                is_must_understand: false,
                                is_shared: false,
                                is_default_label: #is_default_label,
                                is_external: false,
                            }
                        }
                        });
                        let variant_sample = quote! {
                            Self::#variant_ident(<#variant_ty as ::dust_dds::xtypes::data_storage::DataStorageMapping>::try_from_storage(
                              src.remove_value(#variant_index_unsuffixed as u32).ok()?
                            ).ok()?),
                        };

                        variant_sample_seq.push((
                            variant_attributes.is_default,
                            if variant_attributes.is_default {
                                quote! {_ => #variant_sample}
                            } else {
                                quote! {#(#case_list)|* => #variant_sample}
                            },
                        ));
                        variant_dynamic_sample_seq
                            .push(quote! {Self::#variant_ident (a) => {
                                data.set_value(0, <#discriminator_type as ::dust_dds::xtypes::data_storage::DataStorageMapping>::into_storage(#first_discriminator));
                                data.set_value(#variant_index_unsuffixed as u32, ::dust_dds::xtypes::data_storage::DataStorageMapping::into_storage(a));
                            }});
                    }
                    Fields::Unit => {
                        variant_list.push(quote!{ dust_dds::xtypes::dynamic_type::DynamicTypeMember {
                            descriptor: dust_dds::xtypes::dynamic_type::MemberDescriptor {
                                name: #variant_name,
                                id: #variant_index_unsuffixed as u32,
                                r#type: dust_dds::xtypes::dynamic_type::DynamicType {
                                    descriptor: &dust_dds::xtypes::dynamic_type::TypeDescriptor {
                                        kind: dust_dds::xtypes::dynamic_type::TypeKind::NONE,
                                        name: "",
                                        base_type: None,
                                        discriminator_type: None,
                                        bound: &[],
                                        element_type: None,
                                        key_element_type: None,
                                        extensibility_kind: dust_dds::xtypes::dynamic_type::ExtensibilityKind::Final,
                                        is_nested: false,
                                        is_autoid_hash: false,
                                    },
                                    member_list: &[],
                                },
                                default_value: None,
                                index: #variant_index_unsuffixed as u32,
                                try_construct_kind: dust_dds::xtypes::dynamic_type::TryConstructKind::Discard,
                                label: &[#(#case_list as i32,)*],
                                is_key: false,
                                is_optional: false,
                                is_must_understand: false,
                                is_shared: false,
                                is_default_label: #is_default_label,
                                is_external: false,
                            }
                        }
                        });
                        let variant_sample = quote! {
                            Self::#variant_ident,
                        };

                        variant_sample_seq.push((
                            variant_attributes.is_default,
                            if variant_attributes.is_default {
                                quote! {_ => #variant_sample}
                            } else {
                                quote! {#(#case_list)|* => #variant_sample}
                            },
                        ));
                        variant_dynamic_sample_seq.push(quote! {Self::#variant_ident => {
                            data.set_value(0, <#discriminator_type as ::dust_dds::xtypes::data_storage::DataStorageMapping>::into_storage(#first_discriminator));
                        },});
                    }
                    Fields::Named(_) | Fields::Unnamed(_) => {
                        return Err(syn::Error::new(
                            variant.span(),
                            "Only variants with a single field are supported",
                        ));
                    }
                }
            }

            variant_sample_seq.sort_by_key(|(is_default, _)| *is_default);
            let mut variant_sample_seq: Vec<_> =
                variant_sample_seq.into_iter().map(|(_, arm)| arm).collect();
            if !has_default {
                variant_sample_seq.push(quote! {_ => return None,});
            }

            let get_type_quote = quote! {
                const TYPE: dust_dds::xtypes::dynamic_type::DynamicType<'static> =
                    dust_dds::xtypes::dynamic_type::DynamicType {
                        descriptor: #union_descriptor,
                        member_list: &[#(#variant_list,)*]
                    };
            };

            let create_dynamic_sample_quote = quote! {
                match self {
                    #(#variant_dynamic_sample_seq)*
                }
            };

            let create_sample_quote = quote! {
                let disc =
                    <#discriminator_type as ::dust_dds::xtypes::data_storage::DataStorageMapping>::try_from_storage(
                        src.remove_value(0).ok()?,
                    )
                    .ok()?;
                Some(match disc {
                    #(#variant_sample_seq)*
                })
            };
            Ok((
                get_type_quote,
                create_dynamic_sample_quote,
                create_sample_quote,
            ))
        }
        syn::Data::Enum(xtypes_enum) => {
            let enum_type_attributes = get_enumerated_type_attributes(input)?;
            let type_name = enum_type_attributes.name;
            let is_nested = enum_type_attributes.is_nested;
            // Note: Mapping has to be done with a match self strategy because the enum might not be copy so casting it using e.g. "self as i64" would
            // be consuming it.
            let discriminator_type = match enum_type_attributes.bit_bound {
                BitBound::I8 => {
                    quote! {<i8 as dust_dds::xtypes::type_support::Type>::TYPE}
                }
                BitBound::I16 => {
                    quote! {<i16 as dust_dds::xtypes::type_support::Type>::TYPE}
                }
                BitBound::I32 => {
                    quote! {<i32 as dust_dds::xtypes::type_support::Type>::TYPE}
                }
            };

            let discriminator_dynamic_value = match enum_type_attributes.bit_bound {
                BitBound::I8 => quote! {data.set_int8_value(0, self as i8).unwrap();},
                BitBound::I16 => quote! {data.set_int16_value(0, self as i16).unwrap();},
                BitBound::I32 => quote! {data.set_int32_value(0, self as i32).unwrap();},
            };

            let discriminator_sample = match enum_type_attributes.bit_bound {
                BitBound::I8 => quote! {*src.get_int8_value(0).ok()?},
                BitBound::I16 => quote! {*src.get_int16_value(0).ok()?},
                BitBound::I32 => quote! {*src.get_int32_value(0).ok()?},
            };

            let bound = match enum_type_attributes.bit_bound {
                BitBound::I8 => 8u32,
                BitBound::I16 => 16u32,
                BitBound::I32 => 32u32,
            };

            let extensibility_kind = match enum_type_attributes.extensibility {
                Extensibility::Final => {
                    quote! {dust_dds::xtypes::dynamic_type::ExtensibilityKind::Final}
                }
                Extensibility::Appendable => {
                    quote! {dust_dds::xtypes::dynamic_type::ExtensibilityKind::Appendable}
                }
                Extensibility::Mutable => {
                    return Err(syn::Error::new(
                        input.span(),
                        "Enumerations can only have 'final' or 'appendable' extensibility",
                    ));
                }
            };

            let enum_descriptor = quote! {
                &dust_dds::xtypes::dynamic_type::TypeDescriptor {
                    kind: dust_dds::xtypes::dynamic_type::TypeKind::ENUM,
                    name: #type_name,
                    base_type: None,
                    discriminator_type: Some(#discriminator_type),
                    bound: &[#bound],
                    element_type: None,
                    key_element_type: None,
                    extensibility_kind: #extensibility_kind,
                    is_nested: #is_nested,
                    is_autoid_hash: false,
                }
            };

            let enum_variant_mapping = read_enum_variant_discriminant_mapping(xtypes_enum);
            let has_explicit_default = xtypes_enum.variants.iter().any(|v| {
                get_enum_variant_attributes(v)
                    .map(|a| a.is_default)
                    .unwrap_or(false)
            });

            let mut member_list = Vec::new();
            let mut create_sample_quote_variants = Vec::new();

            for (variant_index, (variant, (_, variant_discriminant))) in xtypes_enum
                .variants
                .iter()
                .zip(enum_variant_mapping.iter())
                .enumerate()
            {
                let variant_attributes = get_enum_variant_attributes(variant)?;
                let variant_ident = &variant.ident;
                let variant_name = variant_attributes.name;
                let is_default_label = if has_explicit_default {
                    variant_attributes.is_default
                } else {
                    variant_index == 0
                };
                let variant_index_u32 = variant_index as u32;
                let discriminant_i32 = *variant_discriminant;

                create_sample_quote_variants
                    .push(quote! {#discriminant_i32 => Self::#variant_ident,});

                member_list.push(quote! {
                    dust_dds::xtypes::dynamic_type::DynamicTypeMember {
                        descriptor: dust_dds::xtypes::dynamic_type::MemberDescriptor {
                            name: #variant_name,
                            id: #variant_index_u32,
                            r#type: #discriminator_type,
                            default_value: None,
                            index: #variant_index_u32,
                            try_construct_kind: dust_dds::xtypes::dynamic_type::TryConstructKind::Discard,
                            label: &[#discriminant_i32],
                            is_key: false,
                            is_optional: false,
                            is_must_understand: false,
                            is_shared: false,
                            is_default_label: #is_default_label,
                            is_external: false,
                        }
                    }
                });
            }

            let get_type_quote = quote! {
                const TYPE: dust_dds::xtypes::dynamic_type::DynamicType<'static> =
                    dust_dds::xtypes::dynamic_type::DynamicType {
                        descriptor: #enum_descriptor,
                        member_list: &[#(#member_list,)*]
                    };
            };

            let create_dynamic_sample_quote = quote! {
                #discriminator_dynamic_value
            };
            let create_sample_quote = quote! {
                    let discriminator = #discriminator_sample as i32;
                    Some(match discriminator {
                        #(#create_sample_quote_variants)*
                        _ => return None,
                    })
            };

            Ok((
                get_type_quote,
                create_dynamic_sample_quote,
                create_sample_quote,
            ))
        }
        syn::Data::Union(data_union) => Err(syn::Error::new(
            data_union.union_token.span,
            "Rust union not supported in Dust DDS. For IDL union mapping use enum with types in variants.",
        )),
    }?;

    Ok(quote! {
        #[automatically_derived]
        impl #impl_generics dust_dds::xtypes::type_support::TypeSupport for #ident #type_generics #where_clause {
            fn create_sample(src: &mut dust_dds::xtypes::dynamic_type::DynamicData<'static>) -> ::core::option::Option<Self> {
                #create_sample_quote
            }

            fn create_dynamic_sample(self) -> dust_dds::xtypes::dynamic_type::DynamicData<'static> {
                let mut data = dust_dds::xtypes::dynamic_type::DynamicDataFactory::create_data(Self::get_type());
                #create_dynamic_sample_quote
                data
            }
        }

        #[automatically_derived]
        impl #impl_generics dust_dds::xtypes::type_support::Type for #ident #type_generics #where_clause {
            #get_type_quote
        }
    })
}

pub fn is_enum_xtypes_union(data_enum: &DataEnum) -> bool {
    data_enum
        .variants
        .iter()
        .any(|v| !matches!(&v.fields, Fields::Unit))
}
