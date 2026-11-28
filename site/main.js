(function(){
var bg=document.querySelector('.hero .bg');
var rm=matchMedia('(prefers-reduced-motion: reduce)').matches;
if(bg&&!rm){addEventListener('scroll',function(){bg.style.transform='translateY('+(scrollY*0.35)+'px) scale(1.05)'},{passive:true});}
// dust motes
var c=document.getElementById('dust');
if(c&&!rm){var x=c.getContext('2d'),W,H,P=[];function rs(){W=c.width=c.offsetWidth;H=c.height=c.offsetHeight}rs();addEventListener('resize',rs);
for(var i=0;i<70;i++)P.push({x:Math.random()*1e3,y:Math.random()*1e3,r:Math.random()*2+.5,s:Math.random()*.6+.2,g:Math.random()<.12});
(function f(){x.clearRect(0,0,W,H);P.forEach(function(p){p.x+=p.s*1.6;p.y+=Math.sin(p.x/60)*.3;if(p.x>W)p.x=-5;if(p.y>H)p.y=0;
x.fillStyle=p.g?'rgba(125,255,58,.8)':'rgba(230,179,106,.55)';x.beginPath();x.arc(p.x%W,p.y%H,p.r,0,6.3);x.fill()});requestAnimationFrame(f)})();}
// geiger counter: clicks quicken near the hero's radioactive bits
var g=document.getElementById('cpm');
if(g){setInterval(function(){var base=18+Math.min(60,scrollY/40);g.textContent=Math.round(base+Math.random()*12)},700);}
// lightbox
var lb=document.getElementById('lb'),li=lb.querySelector('img'),lc=lb.querySelector('span');
document.addEventListener('click',function(e){var t=e.target;if(t.matches('img[data-full]')){li.src=t.dataset.full;lc.textContent=t.alt;lb.classList.add('on')}else if(lb.contains(t)||t===lb){lb.classList.remove('on')}});
addEventListener('keydown',function(e){if(e.key==='Escape')lb.classList.remove('on')});
})();
