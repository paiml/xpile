//! MCP (Model Context Protocol) server.
//!
//! Planned: expose xpile's transpile / repair / inspect tools to IDE
//! assistants like Claude Code, mirroring the pattern in
//! `depyler-mcp` and `decy-mcp`. Not implemented yet: [`McpServer`] only
//! stores a bind address; it registers no tools and starts no transport.
//!
//! TODO: wire up actual MCP transport (likely PMCP SDK).

pub struct McpServer {
    pub bind_addr: String,
}

impl McpServer {
    pub fn new(bind_addr: impl Into<String>) -> Self {
        Self {
            bind_addr: bind_addr.into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::McpServer;

    #[test]
    fn new_keeps_a_str_bind_address_verbatim() {
        let server = McpServer::new("127.0.0.1:8080");
        assert_eq!(server.bind_addr, "127.0.0.1:8080");
    }

    #[test]
    fn new_keeps_an_owned_string_bind_address_verbatim() {
        let server = McpServer::new(String::from("localhost:9000"));
        assert_eq!(server.bind_addr, "localhost:9000");
    }

    #[test]
    fn new_keeps_an_empty_bind_address_empty() {
        let server = McpServer::new("");
        assert_eq!(server.bind_addr, "");
    }
}
