# 消息未读汇总

浏览器扩展通过本机 Hub 的 POST /event 接口上报 oa-unread-today。该事件仅接受 oa-ext 来源，不可通过 POST /launch 启动。

仅传递未读数、状态和时间。扩展在本机完成去重，不要发送消息正文、人员名单或原始页面地址。测试使用虚构数据。参见[总线协议](protocol.md)和[扩展示例](../integrations/oa-ext/README.md)。
