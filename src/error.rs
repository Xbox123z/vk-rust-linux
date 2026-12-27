use std::fmt;

#[derive(Debug, Clone)]
pub enum VkError {
    Api { code: i64, message: String },
    Network(String),
    Parse(String),
    Auth(String),
    Config(String),
    Io(String),
}

impl VkError {
    /// 这些错误码出现时必须立即停手，不要重试（风控/验证码/限流类）。
    pub fn must_stop(&self) -> bool {
        match self {
            VkError::Api { code, .. } => matches!(code, 6 | 9 | 14 | 17 | 29),
            _ => false,
        }
    }

    pub fn user_message_zh(&self) -> String {
        match self {
            VkError::Api { code, message } => {
                let hint = error_code_hint_zh(*code);
                if hint.is_empty() {
                    format!("VK 接口错误（代码 {code}）：{message}")
                } else {
                    format!("VK 接口错误（代码 {code}）：{hint}。原始信息：{message}")
                }
            }
            VkError::Network(e) => format!("网络错误：{e}（请检查网络/代理后重试）"),
            VkError::Parse(e) => format!("响应解析失败：{e}"),
            VkError::Auth(e) => format!("登录授权问题：{e}"),
            VkError::Config(e) => format!("配置问题：{e}"),
            VkError::Io(e) => format!("本机文件问题：{e}"),
        }
    }
}

impl fmt::Display for VkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.user_message_zh())
    }
}
impl std::error::Error for VkError {}

pub type VkResult<T> = Result<T, VkError>;

pub fn error_code_hint_zh(code: i64) -> &'static str {
    match code {
        1 => "未知错误，请稍后再试",
        2 => "应用已关闭，请在 dev.vk.com 检查应用状态",
        3 => "未知方法，接口可能已变更",
        4 => "签名错误",
        5 => "授权失败：令牌无效或已过期，请重新登录",
        6 => "请求太频繁，已自动停手，请等一会儿再操作",
        7 => "当前令牌没有执行此操作的权限（scope 不足），请重新授权并勾选对应权限",
        8 => "请求参数无效",
        9 => "操作太频繁触发平台限制，已自动停手，请过一段时间再试，不要连续重试",
        10 => "VK 服务器内部错误，请稍后再试",
        14 => "需要输入验证码：请到 VK 官方网站/官方 App 完成验证，本客户端不会绕过验证码",
        15 => "访问被拒绝：可能是隐私设置或权限不足",
        17 => "需要账号验证/解冻：请到 VK 官方页面按提示完成（短信/MAX 验证码只能本人操作），本客户端不会绕过",
        18 => "该用户已删除或被封禁",
        29 => "达到平台速率上限，已自动停手，请稍后再试",
        100 => "缺少或写错了必填参数",
        113 => "无效的用户 ID",
        200 => "没有访问该相册/内容的权限",
        203 => "没有访问该社群的权限",
        210 => "社群墙已关闭发帖",
        214 => "没有在该墙发帖的权限",
        900 => "不能给该用户发消息（隐私设置）",
        901 => "不能给该用户发消息（对方未授权或已拉黑）",
        902 => "隐私设置禁止此操作",
        911 => "消息格式无效",
        913 => "消息太长",
        914 => "消息太长",
        1000..=1004 => "消息相关限制，请检查会话状态",
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stop_codes() {
        for c in [6, 9, 14, 17, 29] {
            let e = VkError::Api { code: c, message: "x".into() };
            assert!(e.must_stop(), "code {c} must stop");
        }
        for c in [5, 7, 15, 100] {
            let e = VkError::Api { code: c, message: "x".into() };
            assert!(!e.must_stop(), "code {c} not in stop set");
        }
    }

    #[test]
    fn hints_present() {
        assert!(error_code_hint_zh(14).contains("验证码"));
        assert!(error_code_hint_zh(17).contains("解冻"));
        assert!(error_code_hint_zh(5).contains("重新登录"));
        assert_eq!(error_code_hint_zh(99999), "");
    }
}
