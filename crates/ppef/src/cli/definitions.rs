//! The definitions a configuration names: binary subjects and JSON files are built here, everything else by the host.

use std::rc::Rc;

use futures::future::join_all;

use super::config::{CaseConfig, MetricsExtractorConfig, SutConfig, SutKind};
use super::data;
use super::host::{CliHost, ModuleRequest};
use crate::executor::binary::{BinarySutConfig, BinarySutDefinition, CreateBinarySutOptions};
use crate::host::{CaseDefinition, HostResult, HostValue, MetricsExtractor, SutDefinition};
use crate::types::SutRegistration;

fn request<V: HostValue>(
    host: &dyn CliHost<V>,
    base_dir: &str,
    module: &str,
    export_name: &str,
) -> ModuleRequest {
    ModuleRequest {
        module: module.to_owned(),
        path: host.resolve(Some(base_dir), module),
        export_name: export_name.to_owned(),
        base_dir: base_dir.to_owned(),
    }
}

async fn sut<V: HostValue>(
    host: &dyn CliHost<V>,
    base_dir: &str,
    config: &SutConfig,
) -> HostResult<Rc<dyn SutDefinition<V>>> {
    let registration = SutRegistration {
        id: config.id.clone(),
        name: config.registration.name.clone(),
        version: config.registration.version.clone(),
        role: config.registration.role,
        config: config.config.clone(),
        tags: config.registration.tags.clone(),
        description: config.registration.description.clone(),
    };
    let command = config
        .binary_command
        .as_ref()
        .filter(|command| config.kind == Some(SutKind::Binary) && !command.is_empty());
    if let Some(command) = command {
        let options = CreateBinarySutOptions {
            id: Some(config.id.clone()),
            config: BinarySutConfig {
                command: command.clone(),
                args: config.binary_args.clone().unwrap_or_default(),
                cwd: Some(host.resolve(None, base_dir)),
                input_format: config.binary_input_format,
                output_format: Some(
                    config
                        .binary_output_format
                        .unwrap_or(crate::executor::binary::IoFormat::Json),
                ),
                timeout: config.binary_timeout.map(|timeout| timeout as u64),
                ..BinarySutConfig::default()
            },
        };
        return Ok(Rc::new(BinarySutDefinition::new(
            registration,
            options,
            host.process_runner(),
        )));
    }
    let request = request(host, base_dir, &config.module, &config.export_name);
    host.load_sut(&request, &registration).await
}

pub(super) async fn suts<V: HostValue>(
    host: &dyn CliHost<V>,
    base_dir: &str,
    configs: &[SutConfig],
) -> HostResult<Vec<Rc<dyn SutDefinition<V>>>> {
    join_all(configs.iter().map(|config| sut(host, base_dir, config)))
        .await
        .into_iter()
        .collect()
}

async fn case<V: HostValue>(
    host: &dyn CliHost<V>,
    base_dir: &str,
    config: &CaseConfig,
) -> HostResult<Rc<dyn CaseDefinition<V>>> {
    let request = request(host, base_dir, &config.module, &config.export_name);
    if request.path.ends_with(".json") {
        let content = host.file_system().read_file(&request.path).await?;
        return Ok(Rc::new(data::case(&request, &content)?));
    }
    host.load_case(&request).await
}

pub(super) async fn cases<V: HostValue>(
    host: &dyn CliHost<V>,
    base_dir: &str,
    configs: &[CaseConfig],
) -> HostResult<Vec<Rc<dyn CaseDefinition<V>>>> {
    join_all(configs.iter().map(|config| case(host, base_dir, config)))
        .await
        .into_iter()
        .collect()
}

pub(super) async fn metrics<V: HostValue>(
    host: &dyn CliHost<V>,
    base_dir: &str,
    config: &MetricsExtractorConfig,
) -> HostResult<Rc<dyn MetricsExtractor<V>>> {
    let request = request(host, base_dir, &config.module, &config.export_name);
    if request.path.ends_with(".json") {
        let content = host.file_system().read_file(&request.path).await?;
        return Ok(Rc::new(data::metrics(&request, &content)?));
    }
    host.load_metrics(&request).await
}
