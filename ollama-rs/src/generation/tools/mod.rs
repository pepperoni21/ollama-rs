#[cfg_attr(docsrs, doc(cfg(feature = "tool-implementations")))]
#[cfg(feature = "tool-implementations")]
pub mod implementations;

use std::{future::Future, pin::Pin};

use schemars::{generate::SchemaSettings, JsonSchema, Schema};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::Value;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

/// It's highly recommended that the `JsonSchema` has descriptions for all attributes.
/// Descriptions can be defined with `#[schemars(description = "Hi I am an attribute")]` above each attribute
// TODO enforce at compile-time
pub trait Tool: Send + Sync {
    type Params: Parameters;

    fn name() -> &'static str;
    fn description() -> &'static str;

    /// Call the tool.
    /// Note that returning an Err will cause it to be bubbled up. If you want the LLM to handle the error,
    /// return that error as a string.
    fn call(&mut self, parameters: Self::Params) -> impl Future<Output = Result<String>> + Send;
}

pub trait Parameters: DeserializeOwned + JsonSchema {}

impl<P: DeserializeOwned + JsonSchema> Parameters for P {}

pub(crate) trait ToolHolder: Send + Sync {
    fn call(
        &mut self,
        parameters: Value,
    ) -> Pin<Box<dyn Future<Output = Result<String>> + '_ + Send>>;
}

impl<T: Tool> ToolHolder for T {
    fn call(
        &mut self,
        parameters: Value,
    ) -> Pin<Box<dyn Future<Output = Result<String>> + '_ + Send>> {
        Box::pin(async move {
            // Json returned from the model can sometimes be in different formats, see https://github.com/pepperoni21/ollama-rs/issues/210
            // This is a work-around for this issue.
            let wrapped = match serde_json::from_value(parameters.clone()) {
                // We first try with the ToolCallFunction format
                Ok(ToolCallFunction {
                    name, arguments, ..
                }) => Some((name, arguments)),
                Err(_err) => serde_json::from_value::<ToolInfo>(parameters.clone())
                    .ok()
                    .map(|ti| (ti.function.name, ti.function.parameters.to_value())),
            };

            let param = match wrapped {
                Some((name, arguments)) if name == T::name() => serde_json::from_value(arguments)?,
                // The tool can have parameters called `name` and `arguments` itself,
                // so with another name the parameters are first tried as they are.
                Some((_, arguments)) => serde_json::from_value(parameters)
                    .or_else(|_err| serde_json::from_value(arguments))?,
                None => serde_json::from_value(parameters)?,
            };

            T::call(self, param).await
        })
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ToolInfo {
    #[serde(rename = "type")]
    pub tool_type: ToolType,
    pub function: ToolFunctionInfo,
}

impl ToolInfo {
    /// Builds the JSON schema information Ollama needs to make a [`Tool`]
    /// available to the model.
    pub fn new<P: Parameters, T: Tool<Params = P>>() -> Self {
        let mut settings = SchemaSettings::draft07();
        settings.inline_subschemas = true;
        let generator = settings.into_generator();

        let parameters = generator.into_root_schema_for::<T::Params>();

        Self {
            tool_type: ToolType::Function,
            function: ToolFunctionInfo {
                name: T::name().to_string(),
                description: T::description().to_string(),
                parameters,
            },
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum ToolType {
    #[serde(rename = "function")]
    Function,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ToolFunctionInfo {
    pub name: String,
    pub description: String,
    pub parameters: Schema,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ToolCall {
    /// ID the model assigned to this call, if any. Send it back as the
    /// `tool_call_id` of the matching `tool` message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub function: ToolCallFunction,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ToolCallFunction {
    pub name: String,
    /// Position of this call within the response, when the model makes
    /// several tool calls in one turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub index: Option<u32>,
    // I don't love this (the Value)
    // But fixing it would be a big effort
    // FIXME
    #[serde(alias = "parameters")]
    pub arguments: Value,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[derive(Deserialize, JsonSchema)]
    struct ProgramParams {
        name: String,
        arguments: Vec<String>,
    }

    struct RunProgram;

    impl Tool for RunProgram {
        type Params = ProgramParams;

        fn name() -> &'static str {
            "run_program"
        }

        fn description() -> &'static str {
            "Runs a program."
        }

        async fn call(&mut self, params: ProgramParams) -> Result<String> {
            Ok(format!("{} {}", params.name, params.arguments.join(" ")))
        }
    }

    #[tokio::test]
    async fn call_keeps_parameters_named_like_a_tool_call() {
        let parameters = json!({"name": "ls", "arguments": ["-l", "src"]});

        let result = ToolHolder::call(&mut RunProgram, parameters).await;

        assert_eq!(result.unwrap(), "ls -l src");
    }

    #[tokio::test]
    async fn call_unwraps_a_tool_call_in_the_parameters() {
        let arguments = json!({"name": "ls", "arguments": ["-l", "src"]});
        let cases = [
            json!({"name": "run_program", "arguments": arguments}),
            json!({"name": "run_program", "parameters": arguments}),
            json!({"name": "Run program", "parameters": arguments}),
            json!({
                "type": "function",
                "function": {"name": "run_program", "description": "", "parameters": arguments},
            }),
        ];

        for parameters in cases {
            let result = ToolHolder::call(&mut RunProgram, parameters.clone()).await;

            assert_eq!(result.unwrap(), "ls -l src", "parameters {parameters}");
        }
    }
}
