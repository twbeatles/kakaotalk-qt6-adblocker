'use strict';

// Explicitly opt-in runtime research. Inspect QML ids and geometry only;
// never read message text, model contents, credentials, or arbitrary properties.
const cfg = __CONFIG__;
if (Process.arch !== 'x64' || Process.platform !== 'windows') throw new Error('Windows x64 required');
const core = Process.getModuleByName('Qt6Core.dll');
const gui = Process.getModuleByName('Qt6Gui.dll');
const quick = Process.getModuleByName('Qt6Quick.dll');
const qml = Process.getModuleByName('Qt6Qml.dll');
const user = Process.getModuleByName('user32.dll');
for (const module of [core,gui,quick,qml]) {
  const expected=(cfg.imageDirectory+'\\'+module.name).toLowerCase().replace(/\//g,'\\');
  if(module.path.toLowerCase().replace(/\//g,'\\')!==expected) throw new Error('Unexpected Qt DLL location');
}
function fn(module, name, ret, args) {
  return new NativeFunction(module.getExportByName(name), ret, args);
}
const metaClassName = fn(core, '?className@QMetaObject@@QEBAPEBDXZ', 'pointer', ['pointer']);
const deallocate = fn(core, '?deallocate@QArrayData@@SAXPEAU1@_J1@Z', 'void', ['pointer','int64','int64']);
// Release the extra references returned by Qt's value-returned QList API.
// The atomic operation is compiled in Frida-owned memory, not app code.
const refOps = new CModule(`
int decrement(volatile int *p) {
  int old = -1;
  __asm__ volatile ("lock xaddl %0, %1" : "+r"(old), "+m"(*p) :: "memory");
  return old - 1;
}
`);
const decrement = new NativeFunction(refOps.decrement,'int',['pointer']);
const refTest=Memory.alloc(4); refTest.writeS32(2);
if(decrement(refTest)!==1 || decrement(refTest)!==0) throw new Error('Atomic reference helper self-check failed');
const allWindows = fn(gui, '?allWindows@QGuiApplication@@SA?AV?$QList@PEAVQWindow@@@@XZ', 'pointer', ['pointer']);
const windowTitle = fn(gui, '?title@QWindow@@QEBA?AVQString@@XZ', 'pointer', ['pointer','pointer']);
const contentItem = fn(quick, '?contentItem@QQuickWindow@@QEBAPEAVQQuickItem@@XZ', 'pointer', ['pointer']);
const childItems = fn(quick, '?childItems@QQuickItem@@QEBA?AV?$QList@PEAVQQuickItem@@@@XZ', 'pointer', ['pointer','pointer']);
const clearString = fn(core, '?clear@QString@@QEAAXXZ', 'void', ['pointer']);
const contextForObject = fn(qml, '?contextForObject@QQmlEngine@@SAPEAVQQmlContext@@PEBVQObject@@@Z', 'pointer', ['pointer']);
const nameForObject = fn(qml, '?nameForObject@QQmlContext@@QEBA?AVQString@@PEBVQObject@@@Z', 'pointer', ['pointer','pointer','pointer']);
const width = fn(quick, '?width@QQuickItem@@QEBANXZ', 'double', ['pointer']);
const height = fn(quick, '?height@QQuickItem@@QEBANXZ', 'double', ['pointer']);
const visible = fn(quick, '?isVisible@QQuickItem@@QEBA_NXZ', 'bool', ['pointer']);
const setVisible = new NativeFunction(quick.getExportByName('?setVisible@QQuickItem@@QEAAX_N@Z'), 'void', ['pointer','bool'], {traps:'all'});
const post = fn(user, 'PostMessageW', 'bool', ['pointer','uint','pointer','pointer']);
const getThread = fn(user, 'GetWindowThreadProcessId', 'uint', ['pointer','pointer']);
const hwnd = ptr(cfg.hwnd);
const actualPid = Memory.alloc(4);
const guiThread = getThread(hwnd, actualPid);
if (!guiThread || actualPid.readU32() !== Process.id) throw new Error('Main HWND/PID mismatch');

function listPointers(list) {
  const size = list.add(16).readS64().toNumber();
  if (size < 0 || size > 10000) throw new Error('Unexpected Qt6 QList layout');
  const data = list.add(8).readPointer();
  const out = [];
  for (let i=0; i<size; i++) out.push(data.add(i*8).readPointer());
  return out;
}
function ownedPointers(list) {
  try { return listPointers(list); }
  finally {
    const header=list.readPointer();
    if(!header.isNull()) {
      if(header.readS32()<1) throw new Error('Unexpected Qt array reference count');
      if(decrement(header)===0) deallocate(header,8,8);
    }
  }
}
function qtString(buf, max) {
  const size = buf.add(16).readS64().toNumber();
  if (size < 0 || size > max) throw new Error('Unexpected Qt6 QString layout');
  const data = buf.add(8).readPointer();
  return size ? data.readUtf16String(size) : '';
}
function className(obj) {
  const virtualMetaObject = new NativeFunction(obj.readPointer().readPointer(), 'pointer', ['pointer']);
  return metaClassName(virtualMetaObject(obj)).readUtf8String();
}
function qmlId(obj) {
  const context = contextForObject(obj);
  if (context.isNull()) return '';
  const out = Memory.alloc(24);
  nameForObject(context, out, obj); // MSVC member sret follows `this`.
  try { return qtString(out, 128); } finally { clearString(out); }
}

function inspect() {
  const out = Memory.alloc(24);
  allWindows(out);
  const main = [];
  for (const window of ownedPointers(out)) {
    const name = Memory.alloc(24);
    windowTitle(window, name);
    // Compare locally; never transmit titles of any other window.
    const len = name.add(16).readS64().toNumber();
    if (len === 4 && qtString(name, 4) === '\uCE74\uCE74\uC624\uD1A1') main.push(window);
    clearString(name);
  }
  if (main.length !== 1) throw new Error('Expected one main KakaoTalk QQuickWindow');
  const root = contentItem(main[0]);
  const nodes = [];
  const stack = [[root, 0, null]];
  const seen = new Set();
  let depthLimited=false;
  while (stack.length && nodes.length < 1200) {
    const [obj, depth, parent] = stack.pop();
    if(depth>14) {depthLimited=true;continue;}
    if (obj.isNull() || seen.has(obj.toString())) continue;
    seen.add(obj.toString());
    const cls = className(obj);
    const id = qmlId(obj);
    // QObject children are observed without message/model property reads.
    const node = {pointer: obj.toString(), parent, depth, class: cls, qml_id: id};
    nodes.push(node);
    const visualChildren = Memory.alloc(24);
    childItems(obj, visualChildren);
    for (const child of ownedPointers(visualChildren).reverse()) stack.push([child,depth+1,obj.toString()]);
  }
  const relevant = nodes.filter(n => /mainWindowContent|bannerLoader|^content$|^banner$/.test(n.qml_id));
  for (const node of relevant) {
    const obj = ptr(node.pointer);
    node.width = width(obj); node.height = height(obj); node.visible = visible(obj);
  }
  return {pid:Process.id, gui_thread:guiThread, root:root.toString(), node_count:nodes.length,
    incomplete:stack.length>0, depth_limited:depthLimited, relevant, structure:nodes.filter(n => n.depth <= 6 || /banner/i.test(n.qml_id))};
}

let ownedChange = null;
let enforcementCount=0;
let maintenanceCount=0;
let internalWrite=false;
const visibilityHook=Interceptor.attach(quick.getExportByName('?setVisible@QQuickItem@@QEAAX_N@Z'), {
  onEnter(args) {
    if(ownedChange && args[0].equals(ptr(ownedChange.pointer)) && Process.getCurrentThreadId()===guiThread) {
      const requested=(args[1].toUInt32() & 0xff)!==0;
      if(!internalWrite) ownedChange.desiredVisible=requested;
      if(requested) enforcementCount++;
      args[1]=ptr(0);
    }
  }
});
const destructorHook=Interceptor.attach(quick.getExportByName('??1QQuickItem@@UEAA@XZ'), {
  onEnter(args) {
    if(ownedChange && args[0].equals(ptr(ownedChange.pointer))) {
      ownedChange=null;
      send({event:'owned-loader-destroyed',action:'cleared-pointer-without-restoring'});
    }
  }
});
function validateCandidate(report) {
  if (report.incomplete) throw new Error('Incomplete visual tree');
  const exactly = id => {
    const found=report.relevant.filter(n=>n.qml_id===id);
    if(found.length!==1) throw new Error('Ambiguous QML id: '+id);
    return found[0];
  };
  const main=exactly('mainWindowContent'), content=exactly('content');
  const loader=exactly('bannerLoader'), banner=exactly('banner');
  const columns=report.structure.filter(n=>n.pointer===loader.parent && n.class==='QQuickColumnLayout' && n.parent===main.pointer);
  if(!main.class.startsWith('MainWindowContent_QMLTYPE_') ||
     !content.class.startsWith('StackView_QMLTYPE_') ||
     loader.class!=='QQuickLoader' || !banner.class.startsWith('AdBanner_QMLTYPE_') ||
     columns.length!==1 || loader.parent!==content.parent || banner.parent!==loader.pointer ||
     (loader.width-main.width)>1 || loader.height<80 || loader.height>220 /* fixed creative may be narrower than a wider window; only overflow is denied */) {
    throw new Error('QML structure/geometry fence failed');
  }
  return {main,content,loader,banner};
}
function perform(action) {
  if(action==='maintain') {
    if(ownedChange && visible(ptr(ownedChange.pointer))) {
      internalWrite=true;
      try { setVisible(ptr(ownedChange.pointer),0); maintenanceCount++; }
      finally { internalWrite=false; }
    }
    return {owned:ownedChange!==null,enforcement_count:enforcementCount,maintenance_count:maintenanceCount};
  }
  const report=inspect();
  if(action==='inspect') return report;
  if(action==='test-gates') {
    validateCandidate(report);
    const mutations={
      incomplete:r=>{r.incomplete=true;},
      foreign_class:r=>{r.relevant.find(n=>n.qml_id==='bannerLoader').class='QQuickRectangle';},
      foreign_parent:r=>{r.relevant.find(n=>n.qml_id==='bannerLoader').parent='0x1';},
      ambiguous_loader:r=>{r.relevant.push({...r.relevant.find(n=>n.qml_id==='bannerLoader')});},
      missing_banner:r=>{r.relevant=r.relevant.filter(n=>n.qml_id!=='banner');}
    };
    const rejected=[];
    for(const [name,mutate] of Object.entries(mutations)) {
      const changed=JSON.parse(JSON.stringify(report)); mutate(changed);
      let denied=false;
      try { validateCandidate(changed); } catch(error) {denied=true;}
      if(!denied) throw new Error('Fence test failed: '+name);
      rejected.push(name);
    }
    return {valid_candidate_accepted:true,mutated_candidates_rejected:rejected,qt_property_writes:0};
  }
  const candidate=validateCandidate(report);
  if(action==='apply') {
    if(ownedChange) throw new Error('Already applied by this session');
    if(!candidate.main.visible || !candidate.loader.visible) throw new Error('Expected visible main and banner Loader');
    // Keep the QML binding intact. The setter hook clamps subsequent native
    // visibility writes to this exact live Loader only, until restore/destroy.
    ownedChange={pointer:candidate.loader.pointer,desiredVisible:!!candidate.loader.visible};
    internalWrite=true;
    try { setVisible(ptr(ownedChange.pointer),0); } finally { internalWrite=false; }
    return {action,changed:ownedChange.pointer,before:report};
  }
  if(action==='restore') {
    if(!ownedChange) return {action,status:'nothing-owned'};
    if(candidate.loader.pointer!==ownedChange.pointer) throw new Error('Loader was recreated; refusing stale-pointer restore');
    const original=ownedChange;
    ownedChange=null;
    setVisible(ptr(original.pointer),original.desiredVisible ? 1 : 0);
    return {action,status:'restored',enforcement_count:enforcementCount,maintenance_count:maintenanceCount};
  }
  if(action==='test-enforcement') {
    if(!ownedChange || candidate.loader.pointer!==ownedChange.pointer) throw new Error('No owned Loader');
    internalWrite=true;
    try { setVisible(ptr(ownedChange.pointer),1); } finally { internalWrite=false; }
    return {simulated_show_write_visible:!!visible(ptr(ownedChange.pointer)),enforcement_count:enforcementCount};
  }
  throw new Error('Unknown action');
}
const pending = [];
let executing = false;
const hook = Interceptor.attach(user.getExportByName('DispatchMessageW'), {
  onLeave() {
    if (Process.getCurrentThreadId() !== guiThread || executing || !pending.length) return;
    executing = true;
    try {
      const task = pending.shift();
      try { task.resolve(perform(task.action)); } catch (e) { task.reject(e); }
    } finally { executing = false; }
  }
});
function request(action) {
    return new Promise((resolve,reject) => {
      const task = {resolve,reject,action}; pending.push(task);
      if (!post(hwnd,0,ptr(0),ptr(0))) { pending.splice(pending.indexOf(task),1); reject(new Error('Wake message failed')); }
      setTimeout(() => { const i=pending.indexOf(task); if(i>=0) {pending.splice(i,1);reject(new Error('GUI dispatch timeout'));} },5000);
    });
}
let maintenancePending=false;
setInterval(() => {
  if(!ownedChange || maintenancePending) return;
  maintenancePending=true;
  request('maintain').catch(error => send({event:'maintenance-error',message:String(error)}))
    .finally(() => { maintenancePending=false; });
},250);
rpc.exports = {
  inspect() { return request('inspect'); },
  testGates() { return request('test-gates'); },
  apply() { return request('apply'); },
  testEnforcement() { return request('test-enforcement'); },
  restore() { return request('restore'); }
};
