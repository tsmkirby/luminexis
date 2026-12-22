//! DX12 has no SPIR-V NoContraction. Compile WGSL to HLSL, mark float locals
//! `precise`, and pass the HLSL through so DXC cannot contract or reassociate.

pub(in crate::gpu) fn spirv_available(device: &wgpu::Device) -> bool {
    device.features().contains(wgpu::Features::SHADER_F64)
        && device.features().contains(wgpu::Features::PASSTHROUGH_SHADERS)
}

pub(in crate::gpu) fn hlsl_available(device: &wgpu::Device) -> bool {
    cfg!(windows)
        && device.features().contains(wgpu::Features::PASSTHROUGH_SHADERS)
        && !device.features().contains(wgpu::Features::SHADER_F64)
}

pub(in crate::gpu) fn precise_shader(
    device: &wgpu::Device,
    label: &str,
    source: &str,
    entry: &str,
    bindings: &[(u32, bool)],
    native_rounding: bool,
) -> (wgpu::ShaderModule, String) {
    let source = if native_rounding {
        source.replacen(
            "const native_rounding = false;",
            "const native_rounding = true;",
            1,
        )
    } else {
        source.to_owned()
    };
    let (hlsl, hlsl_entry) = wgsl_to_precise_hlsl(&source, entry, bindings);
    let module = unsafe {
        device.create_shader_module_passthrough(wgpu::ShaderModuleDescriptorPassthrough {
            label: Some(label),
            hlsl: Some(hlsl.as_str().into()),
            entry_points: vec![wgpu::PassthroughShaderEntryPoint {
                name: hlsl_entry.as_str().into(),
                workgroup_size: (0, 0, 0),
            }]
            .into(),
            ..Default::default()
        })
    };
    (module, hlsl_entry)
}

fn wgsl_to_precise_hlsl(source: &str, entry: &str, bindings: &[(u32, bool)]) -> (String, String) {
    let module = naga::front::wgsl::parse_str(source).unwrap_or_else(|err| {
        panic!("DX12 precise WGSL parse failed: {err}");
    });
    let info = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::all(),
    )
    .validate(&module)
    .unwrap_or_else(|err| panic!("DX12 precise WGSL validate failed: {err}"));

    let mut ordered = bindings.to_vec();
    ordered.sort_by_key(|(binding, _)| *binding);
    let mut srv = 0u32;
    let mut uav = 0u32;
    let mut binding_map = naga::back::hlsl::BindingMap::default();
    for (binding, read_only) in ordered {
        let register = if read_only {
            let current = srv;
            srv += 1;
            current
        } else {
            let current = uav;
            uav += 1;
            current
        };
        binding_map.insert(
            naga::ResourceBinding {
                group: 0,
                binding,
            },
            naga::back::hlsl::BindTarget {
                space: 0,
                register,
                binding_array_size: None,
                dynamic_storage_buffer_offsets_index: None,
                restrict_indexing: true,
            },
        );
    }

    let options = naga::back::hlsl::Options {
        shader_model: naga::back::hlsl::ShaderModel::V6_0,
        binding_map,
        fake_missing_bindings: false,
        ..Default::default()
    };
    let pipeline_options = naga::back::hlsl::PipelineOptions {
        entry_point: Some((naga::ShaderStage::Compute, entry.to_owned())),
    };
    let mut hlsl = String::new();
    let reflection = naga::back::hlsl::Writer::new(&mut hlsl, &options, &pipeline_options)
        .write(&module, &info, None)
        .unwrap_or_else(|err| panic!("DX12 precise HLSL write failed: {err}"));
    let hlsl_entry = reflection
        .entry_point_names
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("DX12 precise HLSL wrote no entry point"))
        .unwrap_or_else(|err| panic!("DX12 precise HLSL entry failed: {err}"));
    (mark_float_locals_precise(&hlsl), hlsl_entry)
}

fn mark_float_locals_precise(hlsl: &str) -> String {
    let mut out = String::with_capacity(hlsl.len() + hlsl.len() / 8);
    for line in hlsl.lines() {
        let trimmed = line.trim_start();
        if is_float_local(trimmed) {
            let indent = &line[..line.len() - trimmed.len()];
            out.push_str(indent);
            out.push_str("precise ");
            out.push_str(trimmed);
        } else {
            out.push_str(line);
        }
        out.push('\n');
    }
    out
}

fn is_float_local(trimmed: &str) -> bool {
    if trimmed.starts_with("precise ") {
        return false;
    }
    let rest = if let Some(rest) = trimmed.strip_prefix("const ") {
        rest
    } else {
        trimmed
    };
    let Some(after_ty) = float_type_prefix(rest) else {
        return false;
    };
    let after_ty = after_ty.trim_start();
    let ident_len = after_ty
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
        .count();
    if ident_len == 0 {
        return false;
    }
    // Function definitions are `float name(`; locals are `float name` / `float name =`.
    !after_ty[ident_len..].trim_start().starts_with('(')
}

fn float_type_prefix(text: &str) -> Option<&str> {
    const TYPES: [&str; 16] = [
        "float4x4", "float4x3", "float4x2", "float3x4", "float3x3", "float3x2", "float2x4",
        "float2x3", "float2x2", "float4", "float3", "float2", "float", "half4", "half3", "half2",
    ];
    for ty in TYPES {
        if let Some(rest) = text.strip_prefix(ty) {
            if rest.starts_with(|c: char| c.is_ascii_whitespace()) {
                return Some(rest);
            }
        }
    }
    None
}
