# Dedicated two-viewer disposable trap fixture. Run only at the documented site.
scoreboard players set #before lootr_swap 0
scoreboard players set #after lootr_swap 0
execute if block 0 100 0 lootr:lootr_trapped_chest if block 1 100 0 minecraft:redstone_wire[power=2] run scoreboard players set #before lootr_swap 1
execute if score #before lootr_swap matches 1 run setblock 0 100 0 minecraft:air
execute if score #before lootr_swap matches 1 run setblock 0 100 0 lootr:lootr_trapped_chest[facing=north,type=single,waterlogged=false]
execute if score #before lootr_swap matches 1 if block 0 100 0 lootr:lootr_trapped_chest if block 1 100 0 minecraft:redstone_wire[power=0] run scoreboard players set #after lootr_swap 1
