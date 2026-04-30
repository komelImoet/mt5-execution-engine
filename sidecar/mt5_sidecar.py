#!/usr/bin/env python3
"""
MT5 Sidecar — thin JSON-RPC bridge between the Rust execution engine and
the MetaTrader5 Python package.

Protocol (via stdin/stdout, one JSON object per line):

    Request:  {"method": "<method>", "params": {...}, "id": <int>}
    Response: {"id": <int>, "result": {...}, "error": {"message": "..."}}

Methods:
    connect         Initialise MT5 connection and log in.
    send_order      Place a new order (market or limit).
    get_positions   Return open positions.
    get_account_info Return equity, balance, margin info.
    close_position  Close an existing position by ticket.
    ping            Health check.
    shutdown        Graceful shutdown.

Requirements:
    pip install MetaTrader5
"""

from __future__ import annotations

import json
import sys
from typing import Any, Dict, Optional

import MetaTrader5 as mt5  # type: ignore


def parse_decimal(v: Optional[str]) -> Optional[float]:
    if v is None:
        return None
    return float(v)


def rpc_error(id: int, message: str) -> Dict[str, Any]:
    return {"id": id, "result": None, "error": {"message": message}}


def rpc_ok(id: int, result: Any) -> Dict[str, Any]:
    return {"id": id, "result": result, "error": None}


def handle_connect(params: Dict[str, Any]) -> Dict[str, Any]:
    login = params.get("login", 0)
    password = params.get("password", "")
    server = params.get("server", "")

    if login and password:
        ok = mt5.login(login=int(login), password=password, server=server)
    else:
        ok = mt5.initialize()

    if not ok:
        err = mt5.last_error()
        return {"result": None, "error": {"message": f"MT5 init/login failed: {err}"}}

    info = mt5.account_info()
    if info is None:
        return {"result": None, "error": {"message": "MT5 account_info() returned None"}}

    return {"result": f"Connected to {info.server} as account #{info.login}", "error": None}


def handle_send_order(params: Dict[str, Any]) -> Dict[str, Any]:
    symbol = params["symbol"]
    action = params["action"]  # "Buy" or "Sell"
    volume = float(params["volume"])
    price = parse_decimal(params.get("price"))
    sl = parse_decimal(params.get("sl"))
    tp = parse_decimal(params.get("tp"))
    comment = params.get("comment", "TradingAgents")

    # Ensure symbol is selected in Market Watch.
    if not mt5.symbol_select(symbol, True):
        return {"result": None, "error": {"message": f"Symbol {symbol} not available"}}

    symbol_info = mt5.symbol_info(symbol)
    if symbol_info is None:
        return {"result": None, "error": {"message": f"No symbol info for {symbol}"}}

    # Build order request.
    request: Dict[str, Any] = {
        "action": mt5.TRADE_ACTION_DEAL,
        "symbol": symbol,
        "volume": volume,
        "type": mt5.ORDER_TYPE_BUY if action == "Buy" else mt5.ORDER_TYPE_SELL,
        "price": price if price else mt5.symbol_info_tick(symbol).ask if action == "Buy" else mt5.symbol_info_tick(symbol).bid,
        "deviation": 20,  # max slippage in points
        "magic": 250430,  # TradingAgents magic number
        "comment": comment[:31],
        "type_time": mt5.ORDER_TIME_GTC,
        "type_filling": mt5.ORDER_FILLING_IOC,
    }

    if sl is not None:
        request["sl"] = sl
    if tp is not None:
        request["tp"] = tp

    result = mt5.order_send(request)
    if result is None:
        err = mt5.last_error()
        return {"result": None, "error": {"message": f"Order send returned None: {err}"}}

    if result.retcode != mt5.TRADE_RETCODE_DONE:
        return {
            "result": None,
            "error": {
                "message": (
                    f"Order rejected: retcode={result.retcode} "
                    f"comment={result.comment}"
                )
            },
        }

    return {
        "result": {
            "ticket": result.order,
            "fill_price": str(result.price),
            "volume": str(result.volume),
            "comment": result.comment,
        },
        "error": None,
    }


def handle_get_positions(_params: Dict[str, Any]) -> Dict[str, Any]:
    positions = mt5.positions_get()
    result = []
    if positions is not None:
        for pos in positions:
            result.append(
                {
                    "ticket": pos.ticket,
                    "symbol": pos.symbol,
                    "direction": "Buy" if pos.type == mt5.POSITION_TYPE_BUY else "Sell",
                    "volume": str(pos.volume),
                    "open_price": str(pos.price_open),
                    "current_price": str(pos.price_current),
                    "sl": str(pos.sl) if pos.sl > 0 else None,
                    "tp": str(pos.tp) if pos.tp > 0 else None,
                    "unrealised_pnl": str(pos.profit),
                    "commission": str(pos.commission + pos.swap),
                    "open_time": str(pos.time),
                    # Notional: in FX, volume * contract_size = notional units
                    "notional": str(pos.volume * (mt5.symbol_info(pos.symbol).trade_contract_size if mt5.symbol_info(pos.symbol) else 1.0)),
                }
            )
    return {"result": result, "error": None}


def handle_get_account_info(_params: Dict[str, Any]) -> Dict[str, Any]:
    info = mt5.account_info()
    if info is None:
        return {"result": None, "error": {"message": "MT5 account_info() returned None"}}
    return {
        "result": {
            "login": info.login,
            "server": info.server,
            "balance": str(info.balance),
            "equity": str(info.equity),
            "margin": str(info.margin),
            "free_margin": str(info.margin_free),
        },
        "error": None,
    }


def handle_close_position(params: Dict[str, Any]) -> Dict[str, Any]:
    ticket = int(params["ticket"])
    pos = mt5.positions_get(ticket=ticket)
    if pos is None or len(pos) == 0:
        return {"result": None, "error": {"message": f"Position {ticket} not found"}}

    pos = pos[0]
    symbol_info = mt5.symbol_info(pos.symbol)
    if symbol_info is None:
        return {"result": None, "error": {"message": f"No symbol info for {pos.symbol}"}}

    close_type = (
        mt5.ORDER_TYPE_SELL if pos.type == mt5.POSITION_TYPE_BUY else mt5.ORDER_TYPE_BUY
    )
    price = (
        mt5.symbol_info_tick(pos.symbol).bid
        if close_type == mt5.ORDER_TYPE_SELL
        else mt5.symbol_info_tick(pos.symbol).ask
    )

    request = {
        "action": mt5.TRADE_ACTION_DEAL,
        "symbol": pos.symbol,
        "volume": pos.volume,
        "type": close_type,
        "position": ticket,
        "price": price,
        "deviation": 20,
        "magic": 250430,
        "comment": "Close via TA",
        "type_time": mt5.ORDER_TIME_GTC,
        "type_filling": mt5.ORDER_FILLING_IOC,
    }

    result = mt5.order_send(request)
    if result is None or result.retcode != mt5.TRADE_RETCODE_DONE:
        return {
            "result": None,
            "error": {"message": f"Close failed: {result.comment if result else 'unknown'}"},
        }

    return {
        "result": {
            "ticket": result.order,
            "fill_price": str(result.price),
            "closed_ticket": ticket,
        },
        "error": None,
    }


METHODS = {
    "connect": handle_connect,
    "send_order": handle_send_order,
    "get_positions": handle_get_positions,
    "get_account_info": handle_get_account_info,
    "close_position": handle_close_position,
}


def main() -> None:
    for line in sys.stdin:
        line = line.strip()
        if not line:
            continue

        try:
            req = json.loads(line)
        except json.JSONDecodeError as e:
            resp = rpc_error(0, f"Invalid JSON: {e}")
            sys.stdout.write(json.dumps(resp) + "\n")
            sys.stdout.flush()
            continue

        method = req.get("method", "")
        params = req.get("params", {})
        req_id = req.get("id", 0)

        if method == "shutdown":
            mt5.shutdown()
            resp = rpc_ok(req_id, "ok")
            sys.stdout.write(json.dumps(resp) + "\n")
            sys.stdout.flush()
            break

        if method == "ping":
            # Check MT5 is still connected
            info = mt5.account_info()
            if info is None:
                resp = rpc_error(req_id, "MT5 disconnected")
            else:
                resp = rpc_ok(req_id, "pong")
            sys.stdout.write(json.dumps(resp) + "\n")
            sys.stdout.flush()
            continue

        handler = METHODS.get(method)
        if handler is None:
            resp = rpc_error(req_id, f"Unknown method: {method}")
        else:
            try:
                handler_resp = handler(params)
                resp = {
                    "id": req_id,
                    "result": handler_resp.get("result"),
                    "error": handler_resp.get("error"),
                }
            except Exception as e:
                resp = rpc_error(req_id, f"Handler error: {e}")

        sys.stdout.write(json.dumps(resp) + "\n")
        sys.stdout.flush()


if __name__ == "__main__":
    main()
