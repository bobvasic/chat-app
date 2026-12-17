var __defProp = Object.defineProperty;
var __name = (target, value) => __defProp(target, "name", { value, configurable: true });

// build/index.js
import { WorkerEntrypoint as Fe } from "cloudflare:workers";
import { tracing as ue } from "cloudflare:workers";
import { tracing as fe } from "cloudflare:workers";
import source ee from "./0f1e1cadb4848c31f5ea45c496173eadfdae5bd7-index_bg.wasm";
var se = Object.defineProperty;
var ae = /* @__PURE__ */ __name((_2, e) => {
  for (var t in e) se(_2, t, { get: e[t], enumerable: true });
}, "ae");
var Q = globalThis.__worker_init_state = { criticalError: false, instanceId: 0 };
var L = {};
ae(L, { isActiveSpan: /* @__PURE__ */ __name(() => be, "isActiveSpan") });
function be(_2) {
  try {
    return fe.getActiveSpan() === _2;
  } catch {
    return false;
  }
}
__name(be, "be");
var x = class {
  static {
    __name(this, "x");
  }
  __destroy_into_raw() {
    let e = this.__wbg_ptr;
    return this.__wbg_ptr = 0, ve.unregister(this), e;
  }
  free() {
    let e = this.__destroy_into_raw();
    o();
    try {
      i.__wbg_containerstartupoptions_free(e, 0);
    } catch (t) {
      c(t);
    }
  }
  get enableInternet() {
    if (this.__wbg_inst !== void 0 && this.__wbg_inst !== s) throw new Error("Invalid stale object from previous Wasm instance");
    let e;
    o();
    try {
      e = i.__wbg_get_containerstartupoptions_enableInternet(this.__wbg_ptr);
    } catch (t) {
      c(t);
    }
    return e === 16777215 ? void 0 : e !== 0;
  }
  get entrypoint() {
    if (this.__wbg_inst !== void 0 && this.__wbg_inst !== s) throw new Error("Invalid stale object from previous Wasm instance");
    let e;
    o();
    try {
      e = i.__wbg_get_containerstartupoptions_entrypoint(this.__wbg_ptr);
    } catch (n) {
      c(n);
    }
    var t = ce(e[0], e[1]);
    return i.__wbindgen_free(e[0], e[1] * 4, 4), t;
  }
  get env() {
    if (this.__wbg_inst !== void 0 && this.__wbg_inst !== s) throw new Error("Invalid stale object from previous Wasm instance");
    let e;
    o();
    try {
      e = i.__wbg_get_containerstartupoptions_env(this.__wbg_ptr);
    } catch (t) {
      c(t);
    }
    return e;
  }
  set enableInternet(e) {
    if (this.__wbg_inst !== void 0 && this.__wbg_inst !== s) throw new Error("Invalid stale object from previous Wasm instance");
    o();
    try {
      i.__wbg_set_containerstartupoptions_enableInternet(this.__wbg_ptr, b(e) ? 16777215 : e ? 1 : 0);
    } catch (t) {
      c(t);
    }
  }
  set entrypoint(e) {
    if (this.__wbg_inst !== void 0 && this.__wbg_inst !== s) throw new Error("Invalid stale object from previous Wasm instance");
    let t = V(e, i.__wbindgen_malloc), n = l;
    o();
    try {
      i.__wbg_set_containerstartupoptions_entrypoint(this.__wbg_ptr, t, n);
    } catch (r) {
      c(r);
    }
  }
  set env(e) {
    if (this.__wbg_inst !== void 0 && this.__wbg_inst !== s) throw new Error("Invalid stale object from previous Wasm instance");
    o();
    try {
      i.__wbg_set_containerstartupoptions_env(this.__wbg_ptr, e);
    } catch (t) {
      c(t);
    }
  }
};
Symbol.dispose && (x.prototype[Symbol.dispose] = x.prototype.free);
var T = class {
  static {
    __name(this, "T");
  }
  __destroy_into_raw() {
    let e = this.__wbg_ptr;
    return this.__wbg_ptr = 0, Ie.unregister(this), e;
  }
  free() {
    let e = this.__destroy_into_raw();
    o();
    try {
      i.__wbg_intounderlyingbytesource_free(e, 0);
    } catch (t) {
      c(t);
    }
  }
  get autoAllocateChunkSize() {
    if (this.__wbg_inst !== void 0 && this.__wbg_inst !== s) throw new Error("Invalid stale object from previous Wasm instance");
    let e;
    o();
    try {
      e = i.intounderlyingbytesource_autoAllocateChunkSize(this.__wbg_ptr);
    } catch (t) {
      c(t);
    }
    return e >>> 0;
  }
  cancel() {
    if (this.__wbg_inst !== void 0 && this.__wbg_inst !== s) throw new Error("Invalid stale object from previous Wasm instance");
    let e = this.__destroy_into_raw();
    o();
    try {
      i.intounderlyingbytesource_cancel(e);
    } catch (t) {
      c(t);
    }
  }
  pull(e) {
    if (this.__wbg_inst !== void 0 && this.__wbg_inst !== s) throw new Error("Invalid stale object from previous Wasm instance");
    let t;
    o();
    try {
      t = i.intounderlyingbytesource_pull(this.__wbg_ptr, e);
    } catch (n) {
      c(n);
    }
    return t;
  }
  start(e) {
    if (this.__wbg_inst !== void 0 && this.__wbg_inst !== s) throw new Error("Invalid stale object from previous Wasm instance");
    o();
    try {
      i.intounderlyingbytesource_start(this.__wbg_ptr, e);
    } catch (t) {
      c(t);
    }
  }
  get type() {
    if (this.__wbg_inst !== void 0 && this.__wbg_inst !== s) throw new Error("Invalid stale object from previous Wasm instance");
    let e;
    o();
    try {
      e = i.intounderlyingbytesource_type(this.__wbg_ptr);
    } catch (t) {
      c(t);
    }
    return ye[e];
  }
};
Symbol.dispose && (T.prototype[Symbol.dispose] = T.prototype.free);
var O = class {
  static {
    __name(this, "O");
  }
  __destroy_into_raw() {
    let e = this.__wbg_ptr;
    return this.__wbg_ptr = 0, xe.unregister(this), e;
  }
  free() {
    let e = this.__destroy_into_raw();
    o();
    try {
      i.__wbg_intounderlyingsink_free(e, 0);
    } catch (t) {
      c(t);
    }
  }
  abort(e) {
    if (this.__wbg_inst !== void 0 && this.__wbg_inst !== s) throw new Error("Invalid stale object from previous Wasm instance");
    let t = this.__destroy_into_raw(), n;
    o();
    try {
      n = i.intounderlyingsink_abort(t, e);
    } catch (r) {
      c(r);
    }
    return n;
  }
  close() {
    if (this.__wbg_inst !== void 0 && this.__wbg_inst !== s) throw new Error("Invalid stale object from previous Wasm instance");
    let e = this.__destroy_into_raw(), t;
    o();
    try {
      t = i.intounderlyingsink_close(e);
    } catch (n) {
      c(n);
    }
    return t;
  }
  write(e) {
    if (this.__wbg_inst !== void 0 && this.__wbg_inst !== s) throw new Error("Invalid stale object from previous Wasm instance");
    let t;
    o();
    try {
      t = i.intounderlyingsink_write(this.__wbg_ptr, e);
    } catch (n) {
      c(n);
    }
    return t;
  }
};
Symbol.dispose && (O.prototype[Symbol.dispose] = O.prototype.free);
var P = class {
  static {
    __name(this, "P");
  }
  __destroy_into_raw() {
    let e = this.__wbg_ptr;
    return this.__wbg_ptr = 0, Ee.unregister(this), e;
  }
  free() {
    let e = this.__destroy_into_raw();
    o();
    try {
      i.__wbg_intounderlyingsource_free(e, 0);
    } catch (t) {
      c(t);
    }
  }
  cancel() {
    if (this.__wbg_inst !== void 0 && this.__wbg_inst !== s) throw new Error("Invalid stale object from previous Wasm instance");
    let e = this.__destroy_into_raw();
    o();
    try {
      i.intounderlyingsource_cancel(e);
    } catch (t) {
      c(t);
    }
  }
  pull(e) {
    if (this.__wbg_inst !== void 0 && this.__wbg_inst !== s) throw new Error("Invalid stale object from previous Wasm instance");
    let t;
    o();
    try {
      t = i.intounderlyingsource_pull(this.__wbg_ptr, e);
    } catch (n) {
      c(n);
    }
    return t;
  }
};
Symbol.dispose && (P.prototype[Symbol.dispose] = P.prototype.free);
var E = class {
  static {
    __name(this, "E");
  }
  __destroy_into_raw() {
    let e = this.__wbg_ptr;
    return this.__wbg_ptr = 0, X.unregister(this), e;
  }
  free() {
    let e = this.__destroy_into_raw();
    o();
    try {
      i.__wbg_ircnetwork_free(e, 0);
    } catch (t) {
      c(t);
    }
  }
  alarm() {
    if (this.__wbg_inst !== void 0 && this.__wbg_inst !== s) throw new Error("Invalid stale object from previous Wasm instance");
    let e;
    o();
    try {
      e = i.ircnetwork_alarm(this.__wbg_ptr);
    } catch (t) {
      c(t);
    }
    return e;
  }
  connect(e) {
    if (this.__wbg_inst !== void 0 && this.__wbg_inst !== s) throw new Error("Invalid stale object from previous Wasm instance");
    let t;
    o();
    try {
      t = i.ircnetwork_connect(this.__wbg_ptr, e);
    } catch (n) {
      c(n);
    }
    return t;
  }
  fetch(e) {
    if (this.__wbg_inst !== void 0 && this.__wbg_inst !== s) throw new Error("Invalid stale object from previous Wasm instance");
    let t;
    o();
    try {
      t = i.ircnetwork_fetch(this.__wbg_ptr, e);
    } catch (n) {
      c(n);
    }
    return t;
  }
  constructor(e, t) {
    let n;
    o();
    try {
      n = i.ircnetwork_new(e, t);
    } catch (r) {
      c(r);
    }
    return this.__wbg_ptr = n, Object.defineProperty(this, "__wbg_inst", { value: s, writable: true }), X.register(this, { ptr: n, instance: s }, this), this;
  }
  webSocketClose(e, t, n, r) {
    if (this.__wbg_inst !== void 0 && this.__wbg_inst !== s) throw new Error("Invalid stale object from previous Wasm instance");
    let a = +t, f = +r, d = m(n, i.__wbindgen_malloc, i.__wbindgen_realloc), h = l, I;
    o();
    try {
      I = i.ircnetwork_webSocketClose(this.__wbg_ptr, e, a, d, h, f);
    } catch (R) {
      c(R);
    }
    return I;
  }
  webSocketError(e, t) {
    if (this.__wbg_inst !== void 0 && this.__wbg_inst !== s) throw new Error("Invalid stale object from previous Wasm instance");
    let n;
    o();
    try {
      n = i.ircnetwork_webSocketError(this.__wbg_ptr, e, t);
    } catch (r) {
      c(r);
    }
    return n;
  }
  webSocketMessage(e, t) {
    if (this.__wbg_inst !== void 0 && this.__wbg_inst !== s) throw new Error("Invalid stale object from previous Wasm instance");
    let n;
    o();
    try {
      n = i.ircnetwork_webSocketMessage(this.__wbg_ptr, e, t);
    } catch (r) {
      c(r);
    }
    return n;
  }
};
Symbol.dispose && (E.prototype[Symbol.dispose] = E.prototype.free);
var v = class _ {
  static {
    __name(this, "_");
  }
  static __wrap(e) {
    let t = Object.create(_.prototype);
    return t.__wbg_ptr = e, Object.defineProperty(t, "__wbg_inst", { value: s, writable: true }), Y.register(t, { ptr: e, instance: s }, t), t;
  }
  __destroy_into_raw() {
    let e = this.__wbg_ptr;
    return this.__wbg_ptr = 0, Y.unregister(this), e;
  }
  free() {
    let e = this.__destroy_into_raw();
    o();
    try {
      i.__wbg_minifyconfig_free(e, 0);
    } catch (t) {
      c(t);
    }
  }
  get css() {
    if (this.__wbg_inst !== void 0 && this.__wbg_inst !== s) throw new Error("Invalid stale object from previous Wasm instance");
    let e;
    o();
    try {
      e = i.__wbg_get_minifyconfig_css(this.__wbg_ptr);
    } catch (t) {
      c(t);
    }
    return e !== 0;
  }
  get html() {
    if (this.__wbg_inst !== void 0 && this.__wbg_inst !== s) throw new Error("Invalid stale object from previous Wasm instance");
    let e;
    o();
    try {
      e = i.__wbg_get_minifyconfig_html(this.__wbg_ptr);
    } catch (t) {
      c(t);
    }
    return e !== 0;
  }
  get js() {
    if (this.__wbg_inst !== void 0 && this.__wbg_inst !== s) throw new Error("Invalid stale object from previous Wasm instance");
    let e;
    o();
    try {
      e = i.__wbg_get_minifyconfig_js(this.__wbg_ptr);
    } catch (t) {
      c(t);
    }
    return e !== 0;
  }
  set css(e) {
    if (this.__wbg_inst !== void 0 && this.__wbg_inst !== s) throw new Error("Invalid stale object from previous Wasm instance");
    o();
    try {
      i.__wbg_set_minifyconfig_css(this.__wbg_ptr, e);
    } catch (t) {
      c(t);
    }
  }
  set html(e) {
    if (this.__wbg_inst !== void 0 && this.__wbg_inst !== s) throw new Error("Invalid stale object from previous Wasm instance");
    o();
    try {
      i.__wbg_set_minifyconfig_html(this.__wbg_ptr, e);
    } catch (t) {
      c(t);
    }
  }
  set js(e) {
    if (this.__wbg_inst !== void 0 && this.__wbg_inst !== s) throw new Error("Invalid stale object from previous Wasm instance");
    o();
    try {
      i.__wbg_set_minifyconfig_js(this.__wbg_ptr, e);
    } catch (t) {
      c(t);
    }
  }
};
Symbol.dispose && (v.prototype[Symbol.dispose] = v.prototype.free);
var k = class {
  static {
    __name(this, "k");
  }
  __destroy_into_raw() {
    let e = this.__wbg_ptr;
    return this.__wbg_ptr = 0, ke.unregister(this), e;
  }
  free() {
    let e = this.__destroy_into_raw();
    o();
    try {
      i.__wbg_r2range_free(e, 0);
    } catch (t) {
      c(t);
    }
  }
  get length() {
    if (this.__wbg_inst !== void 0 && this.__wbg_inst !== s) throw new Error("Invalid stale object from previous Wasm instance");
    let e;
    o();
    try {
      e = i.__wbg_get_r2range_length(this.__wbg_ptr);
    } catch (t) {
      c(t);
    }
    return e[0] === 0 ? void 0 : e[1];
  }
  get offset() {
    if (this.__wbg_inst !== void 0 && this.__wbg_inst !== s) throw new Error("Invalid stale object from previous Wasm instance");
    let e;
    o();
    try {
      e = i.__wbg_get_r2range_offset(this.__wbg_ptr);
    } catch (t) {
      c(t);
    }
    return e[0] === 0 ? void 0 : e[1];
  }
  get suffix() {
    if (this.__wbg_inst !== void 0 && this.__wbg_inst !== s) throw new Error("Invalid stale object from previous Wasm instance");
    let e;
    o();
    try {
      e = i.__wbg_get_r2range_suffix(this.__wbg_ptr);
    } catch (t) {
      c(t);
    }
    return e[0] === 0 ? void 0 : e[1];
  }
  set length(e) {
    if (this.__wbg_inst !== void 0 && this.__wbg_inst !== s) throw new Error("Invalid stale object from previous Wasm instance");
    o();
    try {
      i.__wbg_set_r2range_length(this.__wbg_ptr, !b(e), b(e) ? 0 : e);
    } catch (t) {
      c(t);
    }
  }
  set offset(e) {
    if (this.__wbg_inst !== void 0 && this.__wbg_inst !== s) throw new Error("Invalid stale object from previous Wasm instance");
    o();
    try {
      i.__wbg_set_r2range_offset(this.__wbg_ptr, !b(e), b(e) ? 0 : e);
    } catch (t) {
      c(t);
    }
  }
  set suffix(e) {
    if (this.__wbg_inst !== void 0 && this.__wbg_inst !== s) throw new Error("Invalid stale object from previous Wasm instance");
    o();
    try {
      i.__wbg_set_r2range_suffix(this.__wbg_ptr, !b(e), b(e) ? 0 : e);
    } catch (t) {
      c(t);
    }
  }
};
Symbol.dispose && (k.prototype[Symbol.dispose] = k.prototype.free);
function M() {
  s++, p = null, j = null, F = null, typeof numBytesDecoded < "u" && (numBytesDecoded = 0), typeof l < "u" && (l = 0), $ = false, U = false, B = new WebAssembly.Instance(ee, _e()), i = B.exports, i.__wbindgen_start();
}
__name(M, "M");
function te() {
  let _2;
  o();
  try {
    _2 = i.__worker_init_state();
  } catch (e) {
    c(e);
  }
  return _2;
}
__name(te, "te");
function ne(_2, e, t) {
  let n;
  o();
  try {
    n = i.fetch(_2, e, t);
  } catch (r) {
    c(r);
  }
  return n;
}
__name(ne, "ne");
function _e() {
  return { __proto__: null, "./index_bg.js": { __proto__: null, __wbg_Error_208446807d0d1e30: /* @__PURE__ */ __name(function(e, t) {
    return Error(w(e, t));
  }, "__wbg_Error_208446807d0d1e30"), __wbg_Number_ff192a72a0dcdf6d: /* @__PURE__ */ __name(function(e) {
    return Number(e);
  }, "__wbg_Number_ff192a72a0dcdf6d"), __wbg_String_8564e559799eccda: /* @__PURE__ */ __name(function(e, t) {
    let n = String(t), r = m(n, i.__wbindgen_malloc, i.__wbindgen_realloc), a = l;
    u().setInt32((e >>> 0) + 4, a, true), u().setInt32((e >>> 0) + 0, r, true);
  }, "__wbg_String_8564e559799eccda"), __wbg___wbindgen_bigint_get_as_i64_11da4b52cd0aedef: /* @__PURE__ */ __name(function(e, t) {
    let n = t, r = typeof n == "bigint" ? n : void 0;
    u().setBigInt64((e >>> 0) + 8, b(r) ? BigInt(0) : r, true), u().setInt32((e >>> 0) + 0, !b(r), true);
  }, "__wbg___wbindgen_bigint_get_as_i64_11da4b52cd0aedef"), __wbg___wbindgen_boolean_get_4f1baf9a00be3c74: /* @__PURE__ */ __name(function(e) {
    let t = e, n = typeof t == "boolean" ? t : void 0;
    return b(n) ? 16777215 : n ? 1 : 0;
  }, "__wbg___wbindgen_boolean_get_4f1baf9a00be3c74"), __wbg___wbindgen_debug_string_f249a2a76caa9a55: /* @__PURE__ */ __name(function(e, t) {
    let n = ie(t), r = m(n, i.__wbindgen_malloc, i.__wbindgen_realloc), a = l;
    u().setInt32((e >>> 0) + 4, a, true), u().setInt32((e >>> 0) + 0, r, true);
  }, "__wbg___wbindgen_debug_string_f249a2a76caa9a55"), __wbg___wbindgen_in_3f58a9d3b3a7eed2: /* @__PURE__ */ __name(function(e, t) {
    return e in t;
  }, "__wbg___wbindgen_in_3f58a9d3b3a7eed2"), __wbg___wbindgen_is_bigint_5fa10641e039d3ef: /* @__PURE__ */ __name(function(e) {
    return typeof e == "bigint";
  }, "__wbg___wbindgen_is_bigint_5fa10641e039d3ef"), __wbg___wbindgen_is_function_741ff2bb612836f5: /* @__PURE__ */ __name(function(e) {
    return typeof e == "function";
  }, "__wbg___wbindgen_is_function_741ff2bb612836f5"), __wbg___wbindgen_is_null_c22311b1cc228e3a: /* @__PURE__ */ __name(function(e) {
    return e === null;
  }, "__wbg___wbindgen_is_null_c22311b1cc228e3a"), __wbg___wbindgen_is_null_or_undefined_fb96af93c75460ae: /* @__PURE__ */ __name(function(e) {
    return e == null;
  }, "__wbg___wbindgen_is_null_or_undefined_fb96af93c75460ae"), __wbg___wbindgen_is_object_8b968c3ab8e96595: /* @__PURE__ */ __name(function(e) {
    let t = e;
    return typeof t == "object" && t !== null;
  }, "__wbg___wbindgen_is_object_8b968c3ab8e96595"), __wbg___wbindgen_is_string_fc456fee5d3317de: /* @__PURE__ */ __name(function(e) {
    return typeof e == "string";
  }, "__wbg___wbindgen_is_string_fc456fee5d3317de"), __wbg___wbindgen_is_undefined_be5b34249ff1fc15: /* @__PURE__ */ __name(function(e) {
    return e === void 0;
  }, "__wbg___wbindgen_is_undefined_be5b34249ff1fc15"), __wbg___wbindgen_jsval_eq_38d7bfbe4cc84039: /* @__PURE__ */ __name(function(e, t) {
    return e === t;
  }, "__wbg___wbindgen_jsval_eq_38d7bfbe4cc84039"), __wbg___wbindgen_jsval_loose_eq_b2f214e2e4b30e36: /* @__PURE__ */ __name(function(e, t) {
    return e == t;
  }, "__wbg___wbindgen_jsval_loose_eq_b2f214e2e4b30e36"), __wbg___wbindgen_number_get_934b640d0889af78: /* @__PURE__ */ __name(function(e, t) {
    let n = t, r = typeof n == "number" ? n : void 0;
    u().setFloat64((e >>> 0) + 8, b(r) ? 0 : r, true), u().setInt32((e >>> 0) + 0, !b(r), true);
  }, "__wbg___wbindgen_number_get_934b640d0889af78"), __wbg___wbindgen_reinit_2fe0d0b9c1cc3c21: /* @__PURE__ */ __name(function() {
    U = true;
  }, "__wbg___wbindgen_reinit_2fe0d0b9c1cc3c21"), __wbg___wbindgen_string_get_7ce8eee7fd327545: /* @__PURE__ */ __name(function(e, t) {
    let n = t, r = typeof n == "string" ? n : void 0;
    var a = b(r) ? 0 : m(r, i.__wbindgen_malloc, i.__wbindgen_realloc), f = l;
    u().setInt32((e >>> 0) + 4, f, true), u().setInt32((e >>> 0) + 0, a, true);
  }, "__wbg___wbindgen_string_get_7ce8eee7fd327545"), __wbg___wbindgen_throw_4c88d8bf264fd984: /* @__PURE__ */ __name(function(e, t) {
    throw new WebAssembly.Exception(D, [new Error(w(e, t))]);
  }, "__wbg___wbindgen_throw_4c88d8bf264fd984"), __wbg__wbg_cb_unref_09736879a3f67559: /* @__PURE__ */ __name(function(e) {
    e._wbg_cb_unref();
  }, "__wbg__wbg_cb_unref_09736879a3f67559"), __wbg_acceptWebSocket_9d7d6538d8d4f29e: /* @__PURE__ */ __name(function(e, t, n, r) {
    var a = ce(n, r);
    i.__wbindgen_free(n, r * 4, 4), e.acceptWebSocket(t, a);
  }, "__wbg_acceptWebSocket_9d7d6538d8d4f29e"), __wbg_all_d910ae78adb4ed21: /* @__PURE__ */ __name(function(e) {
    return e.all();
  }, "__wbg_all_d910ae78adb4ed21"), __wbg_bind_2b0b40aaf8eedcaa: /* @__PURE__ */ __name(function(e, t) {
    return e.bind(...t);
  }, "__wbg_bind_2b0b40aaf8eedcaa"), __wbg_body_0da01a9a056907d8: /* @__PURE__ */ __name(function(e) {
    let t = e.body;
    return b(t) ? 0 : g(t);
  }, "__wbg_body_0da01a9a056907d8"), __wbg_body_b86ad4fe78cc379c: /* @__PURE__ */ __name(function(e) {
    let t = e.body;
    return b(t) ? 0 : g(t);
  }, "__wbg_body_b86ad4fe78cc379c"), __wbg_buffer_aca05a93c046db1a: /* @__PURE__ */ __name(function(e) {
    return e.buffer;
  }, "__wbg_buffer_aca05a93c046db1a"), __wbg_byobRequest_18280c78e462544c: /* @__PURE__ */ __name(function(e) {
    let t = e.byobRequest;
    return b(t) ? 0 : g(t);
  }, "__wbg_byobRequest_18280c78e462544c"), __wbg_byteLength_c5f3c188d5252e5b: /* @__PURE__ */ __name(function(e) {
    return e.byteLength;
  }, "__wbg_byteLength_c5f3c188d5252e5b"), __wbg_byteOffset_63cdc7b38f33a45e: /* @__PURE__ */ __name(function(e) {
    return e.byteOffset;
  }, "__wbg_byteOffset_63cdc7b38f33a45e"), __wbg_call_275b78b3b6520b92: /* @__PURE__ */ __name(function(e, t, n, r, a) {
    return e.call(t, n, r, a);
  }, "__wbg_call_275b78b3b6520b92"), __wbg_call_40b008ba32f73991: /* @__PURE__ */ __name(function(e, t) {
    return e.call(t);
  }, "__wbg_call_40b008ba32f73991"), __wbg_call_a410eb4b59ed5965: /* @__PURE__ */ __name(function(e, t, n) {
    return e.call(t, n);
  }, "__wbg_call_a410eb4b59ed5965"), __wbg_call_fc92fee6137d452d: /* @__PURE__ */ __name(function(e, t, n, r) {
    return e.call(t, n, r);
  }, "__wbg_call_fc92fee6137d452d"), __wbg_cancel_b195250778e9d8e7: /* @__PURE__ */ __name(function(e) {
    return e.cancel();
  }, "__wbg_cancel_b195250778e9d8e7"), __wbg_catch_fd4c7ea14fde9d83: /* @__PURE__ */ __name(function(e, t) {
    return e.catch(t);
  }, "__wbg_catch_fd4c7ea14fde9d83"), __wbg_cause_4cdda1b55a30b227: /* @__PURE__ */ __name(function(e) {
    return e.cause;
  }, "__wbg_cause_4cdda1b55a30b227"), __wbg_cf_5fa3ab94364e7be5: /* @__PURE__ */ __name(function(e) {
    let t = e.cf;
    return b(t) ? 0 : g(t);
  }, "__wbg_cf_5fa3ab94364e7be5"), __wbg_cf_ad250c078c876460: /* @__PURE__ */ __name(function(e) {
    let t = e.cf;
    return b(t) ? 0 : g(t);
  }, "__wbg_cf_ad250c078c876460"), __wbg_clearTimeout_1f315b16f1d61bd1: /* @__PURE__ */ __name(function(e) {
    clearTimeout(e);
  }, "__wbg_clearTimeout_1f315b16f1d61bd1"), __wbg_close_294d3f727cb7a844: /* @__PURE__ */ __name(function(e) {
    e.close();
  }, "__wbg_close_294d3f727cb7a844"), __wbg_close_2a8b1ba07b9e0fee: /* @__PURE__ */ __name(function(e, t, n, r) {
    e.close(t, w(n, r));
  }, "__wbg_close_2a8b1ba07b9e0fee"), __wbg_close_bf94aa7e38b9a94b: /* @__PURE__ */ __name(function(e) {
    e.close();
  }, "__wbg_close_bf94aa7e38b9a94b"), __wbg_constructor_76ad3e2c50d259de: /* @__PURE__ */ __name(function(e) {
    return e.constructor;
  }, "__wbg_constructor_76ad3e2c50d259de"), __wbg_databaseSize_3e78e937878e27c8: /* @__PURE__ */ __name(function(e) {
    return e.databaseSize;
  }, "__wbg_databaseSize_3e78e937878e27c8"), __wbg_debug_29e5044b8c3730bb: /* @__PURE__ */ __name(function(e) {
    console.debug(e);
  }, "__wbg_debug_29e5044b8c3730bb"), __wbg_deserializeAttachment_e3cf27087726248d: /* @__PURE__ */ __name(function(e) {
    return e.deserializeAttachment();
  }, "__wbg_deserializeAttachment_e3cf27087726248d"), __wbg_done_57e08d0be6e30c02: /* @__PURE__ */ __name(function(e) {
    return e.done;
  }, "__wbg_done_57e08d0be6e30c02"), __wbg_enqueue_c11626eae1c54509: /* @__PURE__ */ __name(function(e, t) {
    e.enqueue(t);
  }, "__wbg_enqueue_c11626eae1c54509"), __wbg_entries_7bb1459bd9b5c2b9: /* @__PURE__ */ __name(function(e) {
    return Object.entries(e);
  }, "__wbg_entries_7bb1459bd9b5c2b9"), __wbg_error_9b95f63d905893d2: /* @__PURE__ */ __name(function(e, t) {
    console.error(e, t);
  }, "__wbg_error_9b95f63d905893d2"), __wbg_error_d1fc0193610e0e39: /* @__PURE__ */ __name(function(e) {
    console.error(e);
  }, "__wbg_error_d1fc0193610e0e39"), __wbg_exec_7b622f6c4bb1400f: /* @__PURE__ */ __name(function(e, t, n, r) {
    return e.exec(w(t, n), ...r);
  }, "__wbg_exec_7b622f6c4bb1400f"), __wbg_fetch_75b635ec37284ffd: /* @__PURE__ */ __name(function(e, t) {
    return e.fetch(t);
  }, "__wbg_fetch_75b635ec37284ffd"), __wbg_fetch_7ffe54d7e0e5b289: /* @__PURE__ */ __name(function(e, t, n) {
    return e.fetch(w(t, n));
  }, "__wbg_fetch_7ffe54d7e0e5b289"), __wbg_fetch_8991a6a8ea67c83b: /* @__PURE__ */ __name(function(e, t, n, r) {
    return e.fetch(w(t, n), r);
  }, "__wbg_fetch_8991a6a8ea67c83b"), __wbg_fetch_a416b432a33cc077: /* @__PURE__ */ __name(function(e, t, n) {
    return e.fetch(t, n);
  }, "__wbg_fetch_a416b432a33cc077"), __wbg_first_ce26cf4d3a0c7c01: /* @__PURE__ */ __name(function(e, t, n) {
    return e.first(t === 0 ? void 0 : w(t, n));
  }, "__wbg_first_ce26cf4d3a0c7c01"), __wbg_formData_5e03ed6a8f0498f6: /* @__PURE__ */ __name(function(e) {
    return e.formData();
  }, "__wbg_formData_5e03ed6a8f0498f6"), __wbg_getActiveSpan_cb383b42d8248705: /* @__PURE__ */ __name(function(e) {
    let t = e.getActiveSpan();
    return b(t) ? 0 : g(t);
  }, "__wbg_getActiveSpan_cb383b42d8248705"), __wbg_getAlarm_3b02c3aeae3f2bb4: /* @__PURE__ */ __name(function(e, t) {
    return e.getAlarm(t);
  }, "__wbg_getAlarm_3b02c3aeae3f2bb4"), __wbg_getByName_e7c250361d9c34c1: /* @__PURE__ */ __name(function(e, t, n, r) {
    return e.getByName(w(t, n), r);
  }, "__wbg_getByName_e7c250361d9c34c1"), __wbg_getReader_9846a5afec2fb365: /* @__PURE__ */ __name(function(e) {
    return e.getReader();
  }, "__wbg_getReader_9846a5afec2fb365"), __wbg_getTags_40f5d6793de41c83: /* @__PURE__ */ __name(function(e, t, n) {
    let r = t.getTags(n), a = V(r, i.__wbindgen_malloc), f = l;
    u().setInt32((e >>> 0) + 4, f, true), u().setInt32((e >>> 0) + 0, a, true);
  }, "__wbg_getTags_40f5d6793de41c83"), __wbg_getTime_edc91481cbc4cd78: /* @__PURE__ */ __name(function(e) {
    return e.getTime();
  }, "__wbg_getTime_edc91481cbc4cd78"), __wbg_getWebSockets_71597bed5ae8de93: /* @__PURE__ */ __name(function(e, t) {
    let n = t.getWebSockets(), r = V(n, i.__wbindgen_malloc), a = l;
    u().setInt32((e >>> 0) + 4, a, true), u().setInt32((e >>> 0) + 0, r, true);
  }, "__wbg_getWebSockets_71597bed5ae8de93"), __wbg_get_0ae635d02d232017: /* @__PURE__ */ __name(function(e, t) {
    let n = Reflect.get(e, t);
    return b(n) ? 0 : g(n);
  }, "__wbg_get_0ae635d02d232017"), __wbg_get_2080c49015e35254: /* @__PURE__ */ __name(function(e, t) {
    return Reflect.get(e, t);
  }, "__wbg_get_2080c49015e35254"), __wbg_get_556f1c9a5c587e8c: /* @__PURE__ */ __name(function(e, t, n, r) {
    let a = t.get(w(n, r));
    var f = b(a) ? 0 : m(a, i.__wbindgen_malloc, i.__wbindgen_realloc), d = l;
    u().setInt32((e >>> 0) + 4, d, true), u().setInt32((e >>> 0) + 0, f, true);
  }, "__wbg_get_556f1c9a5c587e8c"), __wbg_get_635eea311fa1a291: /* @__PURE__ */ __name(function(e, t) {
    return Reflect.get(e, t);
  }, "__wbg_get_635eea311fa1a291"), __wbg_get_bb8b6b35041e00c9: /* @__PURE__ */ __name(function(e, t) {
    return Reflect.get(e, t >>> 0);
  }, "__wbg_get_bb8b6b35041e00c9"), __wbg_get_d1b8315998437c67: /* @__PURE__ */ __name(function(e, t, n) {
    return e.get(w(t, n));
  }, "__wbg_get_d1b8315998437c67"), __wbg_get_d7176cfb76d71114: /* @__PURE__ */ __name(function(e, t) {
    return e[t >>> 0];
  }, "__wbg_get_d7176cfb76d71114"), __wbg_get_done_3bf2b4a34e149301: /* @__PURE__ */ __name(function(e) {
    let t = e.done;
    return b(t) ? 16777215 : t ? 1 : 0;
  }, "__wbg_get_done_3bf2b4a34e149301"), __wbg_get_index_bba57111ae9b9ed4: /* @__PURE__ */ __name(function(e, t) {
    return e[t >>> 0];
  }, "__wbg_get_index_bba57111ae9b9ed4"), __wbg_get_unchecked_e6325ad374eff861: /* @__PURE__ */ __name(function(e, t) {
    return e[t >>> 0];
  }, "__wbg_get_unchecked_e6325ad374eff861"), __wbg_get_value_9454480da7066d61: /* @__PURE__ */ __name(function(e) {
    return e.value;
  }, "__wbg_get_value_9454480da7066d61"), __wbg_get_with_ref_key_fc601247060b7204: /* @__PURE__ */ __name(function(e, t) {
    return e[t];
  }, "__wbg_get_with_ref_key_fc601247060b7204"), __wbg_headers_5fc0106c076eb731: /* @__PURE__ */ __name(function(e) {
    return e.headers;
  }, "__wbg_headers_5fc0106c076eb731"), __wbg_headers_9ef80dd266706f48: /* @__PURE__ */ __name(function(e) {
    return e.headers;
  }, "__wbg_headers_9ef80dd266706f48"), __wbg_instanceId_5839ec262ea458fe: /* @__PURE__ */ __name(function(e) {
    return e.instanceId;
  }, "__wbg_instanceId_5839ec262ea458fe"), __wbg_instanceof_ArrayBuffer_12cdaa4161423e6b: /* @__PURE__ */ __name(function(e) {
    let t;
    try {
      t = e instanceof ArrayBuffer;
    } catch {
      t = false;
    }
    return t;
  }, "__wbg_instanceof_ArrayBuffer_12cdaa4161423e6b"), __wbg_instanceof_Error_74e3cca0c4a69161: /* @__PURE__ */ __name(function(e) {
    let t;
    try {
      t = e instanceof Error;
    } catch {
      t = false;
    }
    return t;
  }, "__wbg_instanceof_Error_74e3cca0c4a69161"), __wbg_instanceof_File_8b277b2875442560: /* @__PURE__ */ __name(function(e) {
    let t;
    try {
      t = e instanceof File;
    } catch {
      t = false;
    }
    return t;
  }, "__wbg_instanceof_File_8b277b2875442560"), __wbg_instanceof_Map_0b4fc8b62e73f163: /* @__PURE__ */ __name(function(e) {
    let t;
    try {
      t = e instanceof Map;
    } catch {
      t = false;
    }
    return t;
  }, "__wbg_instanceof_Map_0b4fc8b62e73f163"), __wbg_instanceof_Promise_59148c6049d0e3a0: /* @__PURE__ */ __name(function(e) {
    let t;
    try {
      t = e instanceof Promise;
    } catch {
      t = false;
    }
    return t;
  }, "__wbg_instanceof_Promise_59148c6049d0e3a0"), __wbg_instanceof_ReadableStream_ac28304925ec0f96: /* @__PURE__ */ __name(function(e) {
    let t;
    try {
      t = e instanceof ReadableStream;
    } catch {
      t = false;
    }
    return t;
  }, "__wbg_instanceof_ReadableStream_ac28304925ec0f96"), __wbg_instanceof_Response_5b0b4f7f1daeae51: /* @__PURE__ */ __name(function(e) {
    let t;
    try {
      t = e instanceof Response;
    } catch {
      t = false;
    }
    return t;
  }, "__wbg_instanceof_Response_5b0b4f7f1daeae51"), __wbg_instanceof_Uint8Array_d7aeb0dcb3108fea: /* @__PURE__ */ __name(function(e) {
    let t;
    try {
      t = e instanceof Uint8Array;
    } catch {
      t = false;
    }
    return t;
  }, "__wbg_instanceof_Uint8Array_d7aeb0dcb3108fea"), __wbg_isArray_bcf1376d0d732d08: /* @__PURE__ */ __name(function(e) {
    return Array.isArray(e);
  }, "__wbg_isArray_bcf1376d0d732d08"), __wbg_isSafeInteger_1a35ba4d31e71d38: /* @__PURE__ */ __name(function(e) {
    return Number.isSafeInteger(e);
  }, "__wbg_isSafeInteger_1a35ba4d31e71d38"), __wbg_iterator_e4c5e8f68ada7b58: /* @__PURE__ */ __name(function() {
    return Symbol.iterator;
  }, "__wbg_iterator_e4c5e8f68ada7b58"), __wbg_keys_296846770c088f87: /* @__PURE__ */ __name(function(e) {
    return e.keys();
  }, "__wbg_keys_296846770c088f87"), __wbg_length_186163212ffe79c3: /* @__PURE__ */ __name(function(e) {
    return e.length;
  }, "__wbg_length_186163212ffe79c3"), __wbg_length_b03a0fabb109b1e9: /* @__PURE__ */ __name(function(e) {
    return e.length;
  }, "__wbg_length_b03a0fabb109b1e9"), __wbg_limit_188fe2bb2428f646: /* @__PURE__ */ __name(function(e, t) {
    return e.limit(t);
  }, "__wbg_limit_188fe2bb2428f646"), __wbg_log_ff86bbb34c295e21: /* @__PURE__ */ __name(function(e) {
    console.log(e);
  }, "__wbg_log_ff86bbb34c295e21"), __wbg_message_43d8c8f1d543a349: /* @__PURE__ */ __name(function(e) {
    return e.message;
  }, "__wbg_message_43d8c8f1d543a349"), __wbg_method_3d406ebab4dd9853: /* @__PURE__ */ __name(function(e, t) {
    let n = t.method, r = m(n, i.__wbindgen_malloc, i.__wbindgen_realloc), a = l;
    u().setInt32((e >>> 0) + 4, a, true), u().setInt32((e >>> 0) + 0, r, true);
  }, "__wbg_method_3d406ebab4dd9853"), __wbg_minifyconfig_new: /* @__PURE__ */ __name(function(e) {
    return v.__wrap(e);
  }, "__wbg_minifyconfig_new"), __wbg_name_d1fa514fdca6a975: /* @__PURE__ */ __name(function(e) {
    return e.name;
  }, "__wbg_name_d1fa514fdca6a975"), __wbg_name_fd11f69c917c5670: /* @__PURE__ */ __name(function(e) {
    return e.name;
  }, "__wbg_name_fd11f69c917c5670"), __wbg_new_0_36d738a0c8cfac43: /* @__PURE__ */ __name(function() {
    return /* @__PURE__ */ new Date();
  }, "__wbg_new_0_36d738a0c8cfac43"), __wbg_new_13de428334042d26: /* @__PURE__ */ __name(function(e) {
    return new Uint8Array(e);
  }, "__wbg_new_13de428334042d26"), __wbg_new_277c27c26f94cbc2: /* @__PURE__ */ __name(function() {
    return new Headers();
  }, "__wbg_new_277c27c26f94cbc2"), __wbg_new_37eb45aaf5eeb820: /* @__PURE__ */ __name(function() {
    return new Array();
  }, "__wbg_new_37eb45aaf5eeb820"), __wbg_new_3e95cd7386bb9a6c: /* @__PURE__ */ __name(function(e) {
    return new Date(e);
  }, "__wbg_new_3e95cd7386bb9a6c"), __wbg_new_7075786089b89c5e: /* @__PURE__ */ __name(function() {
    return /* @__PURE__ */ new Map();
  }, "__wbg_new_7075786089b89c5e"), __wbg_new_787b9fb330d55d78: /* @__PURE__ */ __name(function(e, t) {
    return new Error(w(e, t));
  }, "__wbg_new_787b9fb330d55d78"), __wbg_new_c6c8cc2ea87be0a5: /* @__PURE__ */ __name(function() {
    return new WebSocketPair();
  }, "__wbg_new_c6c8cc2ea87be0a5"), __wbg_new_cd4348290afae586: /* @__PURE__ */ __name(function() {
    return new Object();
  }, "__wbg_new_cd4348290afae586"), __wbg_new_from_slice_b8daf545a41c6aa0: /* @__PURE__ */ __name(function(e, t) {
    return new Uint8Array(N(e, t));
  }, "__wbg_new_from_slice_b8daf545a41c6aa0"), __wbg_new_typed_e09da9dae6ee5935: /* @__PURE__ */ __name(function(e, t) {
    try {
      var n = { a: e, b: t }, r = /* @__PURE__ */ __name((f, d) => {
        let h = n.a;
        n.a = 0;
        try {
          return he(h, n.b, f, d);
        } finally {
          n.a = h;
        }
      }, "r");
      return new Promise(r);
    } finally {
      n.a = 0;
    }
  }, "__wbg_new_typed_e09da9dae6ee5935"), __wbg_new_with_byte_offset_and_length_3cd32055a417f095: /* @__PURE__ */ __name(function(e, t, n) {
    return new Uint8Array(e, t >>> 0, n >>> 0);
  }, "__wbg_new_with_byte_offset_and_length_3cd32055a417f095"), __wbg_new_with_length_00818aa0a226a550: /* @__PURE__ */ __name(function(e) {
    return new Uint32Array(e >>> 0);
  }, "__wbg_new_with_length_00818aa0a226a550"), __wbg_new_with_length_01b143a7e5dd5a3e: /* @__PURE__ */ __name(function(e) {
    return new Uint8Array(e >>> 0);
  }, "__wbg_new_with_length_01b143a7e5dd5a3e"), __wbg_new_with_opt_buffer_source_and_init_efb63b64b37a12c7: /* @__PURE__ */ __name(function(e, t) {
    return new Response(e, t);
  }, "__wbg_new_with_opt_buffer_source_and_init_efb63b64b37a12c7"), __wbg_new_with_opt_readable_stream_and_init_383c64eccf9e9cc7: /* @__PURE__ */ __name(function(e, t) {
    return new Response(e, t);
  }, "__wbg_new_with_opt_readable_stream_and_init_383c64eccf9e9cc7"), __wbg_new_with_opt_str_and_init_6456bed24baae6fc: /* @__PURE__ */ __name(function(e, t, n) {
    return new Response(e === 0 ? void 0 : w(e, t), n);
  }, "__wbg_new_with_opt_str_and_init_6456bed24baae6fc"), __wbg_new_with_str_and_init_d9f6b5611184e16b: /* @__PURE__ */ __name(function(e, t, n) {
    return new Request(w(e, t), n);
  }, "__wbg_new_with_str_and_init_d9f6b5611184e16b"), __wbg_next_178c1651c11432b3: /* @__PURE__ */ __name(function(e) {
    return e.next;
  }, "__wbg_next_178c1651c11432b3"), __wbg_next_af5ac6a08bb0a717: /* @__PURE__ */ __name(function(e) {
    return e.next();
  }, "__wbg_next_af5ac6a08bb0a717"), __wbg_one_a7f2fe102fc167dc: /* @__PURE__ */ __name(function(e) {
    return e.one();
  }, "__wbg_one_a7f2fe102fc167dc"), __wbg_prepare_cebc4193b863d0e1: /* @__PURE__ */ __name(function(e, t, n) {
    return e.prepare(w(t, n));
  }, "__wbg_prepare_cebc4193b863d0e1"), __wbg_prototypesetcall_13162965d1fe7aa3: /* @__PURE__ */ __name(function(e, t, n) {
    Uint8Array.prototype.set.call(N(e, t), n);
  }, "__wbg_prototypesetcall_13162965d1fe7aa3"), __wbg_push_c9f4893fc209f768: /* @__PURE__ */ __name(function(e, t) {
    return e.push(t);
  }, "__wbg_push_c9f4893fc209f768"), __wbg_queueMicrotask_1e8503a8a690f0a3: /* @__PURE__ */ __name(function(e) {
    return e.queueMicrotask;
  }, "__wbg_queueMicrotask_1e8503a8a690f0a3"), __wbg_queueMicrotask_4a1a4d8dd332373b: /* @__PURE__ */ __name(function(e) {
    queueMicrotask(e);
  }, "__wbg_queueMicrotask_4a1a4d8dd332373b"), __wbg_read_e3bea75dace70752: /* @__PURE__ */ __name(function(e) {
    return e.read();
  }, "__wbg_read_e3bea75dace70752"), __wbg_readable_0e1266f45d9c8253: /* @__PURE__ */ __name(function(e) {
    return e.readable;
  }, "__wbg_readable_0e1266f45d9c8253"), __wbg_redirect_91c06f0ec9414618: /* @__PURE__ */ __name(function(e, t, n) {
    return Response.redirect(w(e, t), n);
  }, "__wbg_redirect_91c06f0ec9414618"), __wbg_releaseLock_8af6f134178670ae: /* @__PURE__ */ __name(function(e) {
    e.releaseLock();
  }, "__wbg_releaseLock_8af6f134178670ae"), __wbg_resolve_dbf78ab4942478b0: /* @__PURE__ */ __name(function(e) {
    return Promise.resolve(e);
  }, "__wbg_resolve_dbf78ab4942478b0"), __wbg_respond_d97c023ee981d1f5: /* @__PURE__ */ __name(function(e, t) {
    e.respond(t >>> 0);
  }, "__wbg_respond_d97c023ee981d1f5"), __wbg_results_a53dc8c379a16c9e: /* @__PURE__ */ __name(function(e) {
    let t = e.results;
    return b(t) ? 0 : g(t);
  }, "__wbg_results_a53dc8c379a16c9e"), __wbg_run_c34e7466f7168d30: /* @__PURE__ */ __name(function(e, t, n, r) {
    return e.run(w(t, n), r);
  }, "__wbg_run_c34e7466f7168d30"), __wbg_run_f7f6a006a1796722: /* @__PURE__ */ __name(function(e) {
    return e.run();
  }, "__wbg_run_f7f6a006a1796722"), __wbg_send_bb2492de0cbf1d99: /* @__PURE__ */ __name(function(e, t) {
    e.send(t);
  }, "__wbg_send_bb2492de0cbf1d99"), __wbg_send_cd51063ca1be4d0f: /* @__PURE__ */ __name(function(e, t, n) {
    e.send(w(t, n));
  }, "__wbg_send_cd51063ca1be4d0f"), __wbg_serializeAttachment_2351aaf07e846d2c: /* @__PURE__ */ __name(function(e, t) {
    e.serializeAttachment(t);
  }, "__wbg_serializeAttachment_2351aaf07e846d2c"), __wbg_setAlarm_a88136f99dde5586: /* @__PURE__ */ __name(function(e, t, n) {
    return e.setAlarm(t, n);
  }, "__wbg_setAlarm_a88136f99dde5586"), __wbg_setTimeout_709c0df061fd42a9: /* @__PURE__ */ __name(function(e, t) {
    return setTimeout(e, t);
  }, "__wbg_setTimeout_709c0df061fd42a9"), __wbg_set_2793479888329cb6: /* @__PURE__ */ __name(function(e, t, n) {
    return Reflect.set(e, t, n);
  }, "__wbg_set_2793479888329cb6"), __wbg_set_8282f7e0d2d01336: /* @__PURE__ */ __name(function(e, t, n) {
    return e.set(t, n);
  }, "__wbg_set_8282f7e0d2d01336"), __wbg_set_bcb0ec2400cfa22e: /* @__PURE__ */ __name(function(e, t, n, r, a) {
    e.set(w(t, n), w(r, a));
  }, "__wbg_set_bcb0ec2400cfa22e"), __wbg_set_body_877d5251e78ca815: /* @__PURE__ */ __name(function(e, t) {
    e.body = t;
  }, "__wbg_set_body_877d5251e78ca815"), __wbg_set_cache_7a23201e29cbd632: /* @__PURE__ */ __name(function(e, t) {
    e.cache = pe[t];
  }, "__wbg_set_cache_7a23201e29cbd632"), __wbg_set_criticalError_4cad52cf541c7fd9: /* @__PURE__ */ __name(function(e, t) {
    e.criticalError = t !== 0;
  }, "__wbg_set_criticalError_4cad52cf541c7fd9"), __wbg_set_d2d33b52458e984a: /* @__PURE__ */ __name(function(e, t, n) {
    e[t >>> 0] = n;
  }, "__wbg_set_d2d33b52458e984a"), __wbg_set_e4b9a833d288759a: /* @__PURE__ */ __name(function(e, t, n) {
    e[t] = n;
  }, "__wbg_set_e4b9a833d288759a"), __wbg_set_feb3714f475485ba: /* @__PURE__ */ __name(function(e, t, n) {
    e.set(N(t, n));
  }, "__wbg_set_feb3714f475485ba"), __wbg_set_headers_07f10dbe49bc0e77: /* @__PURE__ */ __name(function(e, t) {
    e.headers = t;
  }, "__wbg_set_headers_07f10dbe49bc0e77"), __wbg_set_headers_6d75a7df4eb22716: /* @__PURE__ */ __name(function(e, t) {
    e.headers = t;
  }, "__wbg_set_headers_6d75a7df4eb22716"), __wbg_set_instanceId_4fffc42864c25541: /* @__PURE__ */ __name(function(e, t) {
    e.instanceId = t >>> 0;
  }, "__wbg_set_instanceId_4fffc42864c25541"), __wbg_set_method_639e69af35614d36: /* @__PURE__ */ __name(function(e, t, n) {
    e.method = w(t, n);
  }, "__wbg_set_method_639e69af35614d36"), __wbg_set_redirect_a95a432ab7d10765: /* @__PURE__ */ __name(function(e, t) {
    e.redirect = me[t];
  }, "__wbg_set_redirect_a95a432ab7d10765"), __wbg_set_signal_0b2eee78907e5ba7: /* @__PURE__ */ __name(function(e, t) {
    e.signal = t;
  }, "__wbg_set_signal_0b2eee78907e5ba7"), __wbg_set_status_bd9dc81d1c17b108: /* @__PURE__ */ __name(function(e, t) {
    e.status = t;
  }, "__wbg_set_status_bd9dc81d1c17b108"), __wbg_sql_71af6daf7f0d7c34: /* @__PURE__ */ __name(function(e) {
    return e.sql;
  }, "__wbg_sql_71af6daf7f0d7c34"), __wbg_static_accessor_GLOBAL_THIS_003ee833af9699fc: /* @__PURE__ */ __name(function() {
    let e = typeof globalThis > "u" ? void 0 : globalThis;
    return b(e) ? 0 : g(e);
  }, "__wbg_static_accessor_GLOBAL_THIS_003ee833af9699fc"), __wbg_static_accessor_GLOBAL_e4293fb22cbe77da: /* @__PURE__ */ __name(function() {
    let e = typeof global > "u" ? void 0 : global;
    return b(e) ? 0 : g(e);
  }, "__wbg_static_accessor_GLOBAL_e4293fb22cbe77da"), __wbg_static_accessor_INIT_STATE_01b27e48523e399b: /* @__PURE__ */ __name(function() {
    return Q;
  }, "__wbg_static_accessor_INIT_STATE_01b27e48523e399b"), __wbg_static_accessor_SELF_53bb20457401453d: /* @__PURE__ */ __name(function() {
    let e = typeof self > "u" ? void 0 : self;
    return b(e) ? 0 : g(e);
  }, "__wbg_static_accessor_SELF_53bb20457401453d"), __wbg_static_accessor_TRACING_78f7493f39aed848: /* @__PURE__ */ __name(function() {
    return ue;
  }, "__wbg_static_accessor_TRACING_78f7493f39aed848"), __wbg_static_accessor_WINDOW_b5e0810bfecb7feb: /* @__PURE__ */ __name(function() {
    let e = typeof window > "u" ? void 0 : window;
    return b(e) ? 0 : g(e);
  }, "__wbg_static_accessor_WINDOW_b5e0810bfecb7feb"), __wbg_status_cb85b6c8d1769fa1: /* @__PURE__ */ __name(function(e) {
    return e.status;
  }, "__wbg_status_cb85b6c8d1769fa1"), __wbg_storage_ae7a4703b1910c1c: /* @__PURE__ */ __name(function(e) {
    return e.storage;
  }, "__wbg_storage_ae7a4703b1910c1c"), __wbg_then_656f253a5dd7d8ea: /* @__PURE__ */ __name(function(e, t, n) {
    return e.then(t, n);
  }, "__wbg_then_656f253a5dd7d8ea"), __wbg_then_e3f7f2d365708be8: /* @__PURE__ */ __name(function(e, t) {
    return e.then(t);
  }, "__wbg_then_e3f7f2d365708be8"), __wbg_toArray_5a8747416a3274aa: /* @__PURE__ */ __name(function(e) {
    return e.toArray();
  }, "__wbg_toArray_5a8747416a3274aa"), __wbg_url_1be993c7b186415b: /* @__PURE__ */ __name(function(e, t) {
    let n = t.url, r = m(n, i.__wbindgen_malloc, i.__wbindgen_realloc), a = l;
    u().setInt32((e >>> 0) + 4, a, true), u().setInt32((e >>> 0) + 0, r, true);
  }, "__wbg_url_1be993c7b186415b"), __wbg_value_e0f328965e184931: /* @__PURE__ */ __name(function(e) {
    return e.value;
  }, "__wbg_value_e0f328965e184931"), __wbg_view_3b708d3bdaf3fc96: /* @__PURE__ */ __name(function(e) {
    let t = e.view;
    return b(t) ? 0 : g(t);
  }, "__wbg_view_3b708d3bdaf3fc96"), __wbg_waitUntil_7ce48cde9a32fe84: /* @__PURE__ */ __name(function(e, t) {
    e.waitUntil(t);
  }, "__wbg_waitUntil_7ce48cde9a32fe84"), __wbg_warn_228ff2257384d295: /* @__PURE__ */ __name(function(e) {
    console.warn(e);
  }, "__wbg_warn_228ff2257384d295"), __wbg_webSocket_e3522c93f9ebe348: /* @__PURE__ */ __name(function(e) {
    let t = e.webSocket;
    return b(t) ? 0 : g(t);
  }, "__wbg_webSocket_e3522c93f9ebe348"), __wbg_withActiveSpan_56db89ae7eb76f13: /* @__PURE__ */ __name(function(e, t, n) {
    e.withActiveSpan(t, n);
  }, "__wbg_withActiveSpan_56db89ae7eb76f13"), __wbg_writable_b5e40f65dc72ec92: /* @__PURE__ */ __name(function(e) {
    return e.writable;
  }, "__wbg_writable_b5e40f65dc72ec92"), __wbindgen_generic_0000000000000001: /* @__PURE__ */ __name(function(e, t) {
    var n = { a: e, b: t }, r = /* @__PURE__ */ __name(() => {
      let f = n.a;
      n.a = 0;
      try {
        return de(f, n.b);
      } finally {
        n.a = f;
      }
    }, "r");
    return r._wbg_cb_unref = () => n.a = 0, r;
  }, "__wbindgen_generic_0000000000000001"), __wbindgen_generic_0000000000000002: /* @__PURE__ */ __name(function(e, t) {
    return q(e, t, ge);
  }, "__wbindgen_generic_0000000000000002"), __wbindgen_generic_0000000000000003: /* @__PURE__ */ __name(function(e, t) {
    return q(e, t, le);
  }, "__wbindgen_generic_0000000000000003"), __wbindgen_generic_0000000000000004: /* @__PURE__ */ __name(function(e, t) {
    return q(e, t, we);
  }, "__wbindgen_generic_0000000000000004"), __wbindgen_generic_0000000000000005: /* @__PURE__ */ __name(function(e) {
    return e;
  }, "__wbindgen_generic_0000000000000005"), __wbindgen_generic_0000000000000006: /* @__PURE__ */ __name(function(e) {
    return e;
  }, "__wbindgen_generic_0000000000000006"), __wbindgen_generic_0000000000000007: /* @__PURE__ */ __name(function(e, t) {
    return w(e, t);
  }, "__wbindgen_generic_0000000000000007"), __wbindgen_generic_0000000000000008: /* @__PURE__ */ __name(function(e) {
    return BigInt.asUintN(64, e);
  }, "__wbindgen_generic_0000000000000008"), __wbindgen_init_externref_table: /* @__PURE__ */ __name(function() {
    let e = i.__wbindgen_externrefs;
    e.set(0, void 0), e.set(1024, void 0), e.set(1025, null), e.set(1026, true), e.set(1027, false);
  }, "__wbindgen_init_externref_table"), __wbindgen_jstag: WebAssembly.JSTag, __wbindgen_rethrow_critical: /* @__PURE__ */ __name(function(e) {
    throw new Error("Critical error", { cause: e });
  }, "__wbindgen_rethrow_critical") }, "./snippets/worker-sys-3e78a6307044c773/inline0.js": L };
}
__name(_e, "_e");
var D = new WebAssembly.Tag({ parameters: ["externref"] });
var J;
var $ = false;
function re() {
  $ = true;
  try {
    let _2 = H()[i.__abort_handler.value / 4];
    _2 && i.__wbindgen_export.get(_2)();
  } catch {
  }
}
__name(re, "re");
function c(_2) {
  throw _2 instanceof WebAssembly.Exception && _2.is(D) ? _2.getArg(D, 0) : (H()[J] = 1, re(), _2);
}
__name(c, "c");
function o() {
  if (J ??= i.__instance_terminated.value / 4, H()[J]) {
    if ($ || re(), U) {
      M();
      return;
    }
    throw new Error("Module terminated");
  } else U && M();
}
__name(o, "o");
function de(_2, e) {
  o();
  try {
    i.wasm_bindgen_620bae4c4ca883d3___convert__closures_____invoke_______false_(_2, e);
  } catch (t) {
    c(t);
  }
}
__name(de, "de");
function we(_2, e) {
  o();
  try {
    i.wasm_bindgen_620bae4c4ca883d3___convert__closures_____invoke_______true_(_2, e);
  } catch (t) {
    c(t);
  }
}
__name(we, "we");
function ge(_2, e, t) {
  o();
  try {
    i.wasm_bindgen_620bae4c4ca883d3___convert__closures_____invoke___wasm_bindgen_620bae4c4ca883d3___JsValue______true_(_2, e, t);
  } catch (n) {
    c(n);
  }
}
__name(ge, "ge");
function le(_2, e, t) {
  let n;
  o();
  try {
    n = i.wasm_bindgen_620bae4c4ca883d3___convert__closures_____invoke___wasm_bindgen_620bae4c4ca883d3___JsValue__core_37ee0ce0c4cd57d5___result__Result_____wasm_bindgen_620bae4c4ca883d3___JsError___true_(_2, e, t);
  } catch (r) {
    c(r);
  }
  if (n[1]) throw Re(n[0]);
}
__name(le, "le");
function he(_2, e, t, n) {
  o();
  try {
    i.wasm_bindgen_620bae4c4ca883d3___convert__closures_____invoke___js_sys_597cafa9ead941e7___Function_fn_wasm_bindgen_620bae4c4ca883d3___JsValue_____wasm_bindgen_620bae4c4ca883d3___sys__Undefined___js_sys_597cafa9ead941e7___Function_fn_wasm_bindgen_620bae4c4ca883d3___JsValue_____wasm_bindgen_620bae4c4ca883d3___sys__Undefined_______true_(_2, e, t, n);
  } catch (r) {
    c(r);
  }
}
__name(he, "he");
var ye = ["bytes"];
var pe = ["default", "no-store", "reload", "no-cache", "force-cache", "only-if-cached"];
var me = ["follow", "error", "manual"];
var s = 0;
var ve = typeof FinalizationRegistry > "u" ? { register: /* @__PURE__ */ __name(() => {
}, "register"), unregister: /* @__PURE__ */ __name(() => {
}, "unregister") } : new FinalizationRegistry(({ ptr: _2, instance: e }) => {
  e === s && i.__wbg_containerstartupoptions_free(_2, 1);
});
var Ie = typeof FinalizationRegistry > "u" ? { register: /* @__PURE__ */ __name(() => {
}, "register"), unregister: /* @__PURE__ */ __name(() => {
}, "unregister") } : new FinalizationRegistry(({ ptr: _2, instance: e }) => {
  e === s && i.__wbg_intounderlyingbytesource_free(_2, 1);
});
var xe = typeof FinalizationRegistry > "u" ? { register: /* @__PURE__ */ __name(() => {
}, "register"), unregister: /* @__PURE__ */ __name(() => {
}, "unregister") } : new FinalizationRegistry(({ ptr: _2, instance: e }) => {
  e === s && i.__wbg_intounderlyingsink_free(_2, 1);
});
var Ee = typeof FinalizationRegistry > "u" ? { register: /* @__PURE__ */ __name(() => {
}, "register"), unregister: /* @__PURE__ */ __name(() => {
}, "unregister") } : new FinalizationRegistry(({ ptr: _2, instance: e }) => {
  e === s && i.__wbg_intounderlyingsource_free(_2, 1);
});
var X = typeof FinalizationRegistry > "u" ? { register: /* @__PURE__ */ __name(() => {
}, "register"), unregister: /* @__PURE__ */ __name(() => {
}, "unregister") } : new FinalizationRegistry(({ ptr: _2, instance: e }) => {
  e === s && i.__wbg_ircnetwork_free(_2, 1);
});
var Y = typeof FinalizationRegistry > "u" ? { register: /* @__PURE__ */ __name(() => {
}, "register"), unregister: /* @__PURE__ */ __name(() => {
}, "unregister") } : new FinalizationRegistry(({ ptr: _2, instance: e }) => {
  e === s && i.__wbg_minifyconfig_free(_2, 1);
});
var ke = typeof FinalizationRegistry > "u" ? { register: /* @__PURE__ */ __name(() => {
}, "register"), unregister: /* @__PURE__ */ __name(() => {
}, "unregister") } : new FinalizationRegistry(({ ptr: _2, instance: e }) => {
  e === s && i.__wbg_r2range_free(_2, 1);
});
function g(_2) {
  let e = i.__externref_table_alloc();
  return i.__wbindgen_externrefs.set(e, _2), e;
}
__name(g, "g");
var Z = typeof FinalizationRegistry > "u" ? { register: /* @__PURE__ */ __name(() => {
}, "register"), unregister: /* @__PURE__ */ __name(() => {
}, "unregister") } : new FinalizationRegistry((_2) => {
  _2.instance === s && i.__wbindgen_destroy_closure(_2.a, _2.b);
});
function ie(_2) {
  switch (typeof _2) {
    case "number":
    case "boolean":
    case "undefined":
      return `${_2}`;
    case "string":
      return JSON.stringify(_2);
    case "bigint":
      return `${_2}n`;
    case "symbol":
      return _2.description !== void 0 ? `Symbol(${_2.description})` : "Symbol";
    case "function":
      return typeof _2.name == "string" && _2.name !== "" ? `Function(${_2.name})` : "Function";
    case "object": {
      if (_2 === null) return "null";
      if (Array.isArray(_2)) return "[" + Array.from(_2, ie).join(", ") + "]";
      if (_2 instanceof Error) return `${_2.name}: ${_2.message}
${_2.stack}`;
      let e = toString.call(_2), t = /\[object ([^\]]+)\]/.exec(e)?.[1];
      if (t === void 0) return e;
      if (t === "Object") try {
        return "Object(" + JSON.stringify(_2) + ")";
      } catch {
        return "Object";
      }
      return t;
    }
  }
}
__name(ie, "ie");
function ce(_2, e) {
  _2 = _2 >>> 0;
  let t = u(), n = [];
  for (let r = _2; r < _2 + 4 * e; r += 4) n.push(i.__wbindgen_externrefs.get(t.getUint32(r, true)));
  return i.__externref_drop_slice(_2, e), n;
}
__name(ce, "ce");
function N(_2, e) {
  return _2 = _2 >>> 0, A().subarray(_2 / 1, _2 / 1 + e);
}
__name(N, "N");
var p = null;
function u() {
  return (p === null || p.buffer.detached === true || p.buffer.detached === void 0 && p.buffer !== i.memory.buffer) && (p = new DataView(i.memory.buffer)), p;
}
__name(u, "u");
var j = null;
function H() {
  return (j === null || j.byteLength === 0) && (j = new Int32Array(i.memory.buffer)), j;
}
__name(H, "H");
function w(_2, e) {
  return _2 = _2 >>> 0, Se(A().subarray(_2, _2 + e));
}
__name(w, "w");
var F = null;
function A() {
  return (F === null || F.byteLength === 0) && (F = new Uint8Array(i.memory.buffer)), F;
}
__name(A, "A");
function b(_2) {
  return _2 == null;
}
__name(b, "b");
function q(_2, e, t) {
  let n = { a: _2, b: e, cnt: 1, instance: s }, r = /* @__PURE__ */ __name((...a) => {
    if (n.instance !== s) throw new Error("Cannot invoke closure from previous WASM instance");
    n.cnt++;
    let f = n.a;
    n.a = 0;
    try {
      return t(f, n.b, ...a);
    } finally {
      n.a = f, r._wbg_cb_unref();
    }
  }, "r");
  return r._wbg_cb_unref = () => {
    --n.cnt === 0 && (i.__wbindgen_destroy_closure(n.a, n.b), n.a = 0, Z.unregister(n));
  }, Z.register(r, n, n), r;
}
__name(q, "q");
function V(_2, e) {
  let t = e(_2.length * 4, 4) >>> 0;
  for (let n = 0; n < _2.length; n++) {
    let r = g(_2[n]);
    u().setUint32(t + 4 * n, r, true);
  }
  return l = _2.length, t;
}
__name(V, "V");
function m(_2, e, t) {
  if (t === void 0) {
    let d = W.encode(_2), h = e(d.length, 1) >>> 0;
    return A().subarray(h, h + d.length).set(d), l = d.length, h;
  }
  let n = _2.length, r = e(n, 1) >>> 0, a = A(), f = 0;
  for (; f < n; f++) {
    let d = _2.charCodeAt(f);
    if (d > 127) break;
    a[r + f] = d;
  }
  if (f !== n) {
    f !== 0 && (_2 = _2.slice(f)), r = t(r, n, n = f + _2.length * 3, 1) >>> 0;
    let d = A().subarray(r + f, r + n), h = W.encodeInto(_2, d);
    f += h.written, r = t(r, n, f, 1) >>> 0;
  }
  return l = f, r;
}
__name(m, "m");
var U = false;
function Re(_2) {
  let e = i.__wbindgen_externrefs.get(_2);
  return i.__externref_table_dealloc(_2), e;
}
__name(Re, "Re");
var oe = new TextDecoder("utf-8", { ignoreBOM: true });
oe.decode();
function Se(_2) {
  return oe.decode(_2);
}
__name(Se, "Se");
var W = new TextEncoder();
"encodeInto" in W || (W.encodeInto = function(_2, e) {
  let t = W.encode(_2);
  return e.set(t), { read: _2.length, written: t.length };
});
var l = 0;
var B = new WebAssembly.Instance(ee, _e());
var i = B.exports;
i.__wbindgen_start();
Error.stackTraceLimit = 100;
var y = te();
function G() {
  y.criticalError && (console.log("Reinitializing Wasm application"), M(), y.criticalError = false, y.instanceId++);
}
__name(G, "G");
addEventListener("error", (_2) => {
  K(_2.error);
});
function K(_2) {
  _2 instanceof WebAssembly.RuntimeError && (console.error("Critical", _2), y.criticalError = true);
}
__name(K, "K");
var C = class extends Fe {
  static {
    __name(this, "C");
  }
};
C.prototype.fetch = function(e) {
  return ne.call(this, e, this.env, this.ctx);
};
var Ae = { set: /* @__PURE__ */ __name((_2, e, t, n) => Reflect.set(_2.instance, e, t, n), "set"), has: /* @__PURE__ */ __name((_2, e) => Reflect.has(_2.instance, e), "has"), deleteProperty: /* @__PURE__ */ __name((_2, e) => Reflect.deleteProperty(_2.instance, e), "deleteProperty"), apply: /* @__PURE__ */ __name((_2, e, t) => Reflect.apply(_2.instance, e, t), "apply"), construct: /* @__PURE__ */ __name((_2, e, t) => Reflect.construct(_2.instance, e, t), "construct"), getPrototypeOf: /* @__PURE__ */ __name((_2) => Reflect.getPrototypeOf(_2.instance), "getPrototypeOf"), setPrototypeOf: /* @__PURE__ */ __name((_2, e) => Reflect.setPrototypeOf(_2.instance, e), "setPrototypeOf"), isExtensible: /* @__PURE__ */ __name((_2) => Reflect.isExtensible(_2.instance), "isExtensible"), preventExtensions: /* @__PURE__ */ __name((_2) => Reflect.preventExtensions(_2.instance), "preventExtensions"), getOwnPropertyDescriptor: /* @__PURE__ */ __name((_2, e) => Reflect.getOwnPropertyDescriptor(_2.instance, e), "getOwnPropertyDescriptor"), defineProperty: /* @__PURE__ */ __name((_2, e, t) => Reflect.defineProperty(_2.instance, e, t), "defineProperty"), ownKeys: /* @__PURE__ */ __name((_2) => Reflect.ownKeys(_2.instance), "ownKeys") };
var z = { construct(_2, e, t) {
  try {
    G();
    let n = { instance: Reflect.construct(_2, e, t), instanceId: y.instanceId, ctor: _2, args: e, newTarget: t };
    return new Proxy(n, { ...Ae, get(r, a, f) {
      r.instanceId !== y.instanceId && (r.instance = Reflect.construct(r.ctor, r.args, r.newTarget), r.instanceId = y.instanceId);
      let d = Reflect.get(r.instance, a, f);
      return typeof d != "function" ? d : d.constructor === Function ? new Proxy(d, { apply(h, I, R) {
        G();
        try {
          return h.apply(I, R);
        } catch (S) {
          throw K(S), S;
        }
      } }) : new Proxy(d, { async apply(h, I, R) {
        G();
        try {
          return await h.apply(I, R);
        } catch (S) {
          throw K(S), S;
        }
      } });
    } });
  } catch (n) {
    throw y.criticalError = true, n;
  }
} };
var Ce = new Proxy(C, z);
var Le = new Proxy(x, z);
var Ne = new Proxy(E, z);
var qe = new Proxy(v, z);
var De = new Proxy(k, z);
export {
  Le as ContainerStartupOptions,
  Ne as IrcNetwork,
  qe as MinifyConfig,
  De as R2Range,
  Ce as default
};
//# sourceMappingURL=shim.js.map
