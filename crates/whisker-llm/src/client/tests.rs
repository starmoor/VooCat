//! HTTP 客户端的测试：一段段假流，加上本机回环上的假服务。都不碰外网。
//! 子模块导航：纯内存流与错误解析测试 stream、本机回环服务与超时脱敏测试 loopback。

mod loopback;
mod stream;
