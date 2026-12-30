(function(){'use strict';
  const launch=Date.parse('2027-01-01T08:00:00Z');
  const timer=document.getElementById('timer'),status=document.getElementById('launch-status');
  const n=Object.fromEntries([...timer.querySelectorAll('[data-count]')].map(el=>[el.dataset.count,el]));
  function tick(now=Date.now()){
    const remaining=Math.max(0,Math.ceil((launch-now)/1000));
    const values={days:Math.floor(remaining/86400),hours:Math.floor(remaining/3600)%24,minutes:Math.floor(remaining/60)%60,seconds:remaining%60};
    Object.entries(values).forEach(([k,v])=>{n[k].textContent=String(v).padStart(2,'0')});
    if(remaining===0){status.textContent='Launch day is here — downloads will appear when builds are ready.';return true;}
    return false;
  }
  if(!tick()){const interval=setInterval(()=>{if(tick())clearInterval(interval)},250)}
})();